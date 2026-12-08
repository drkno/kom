import React, { useMemo, useState } from 'react';
import { Temporal } from 'temporal-polyfill';
import { loadPastDataForRange, useOptionalPast, type HourRecord } from '../api';
import { floorHour, nightBands, slotsUntil, slotTime } from '../api/series.tsx';
import MetricLanes from '../common/MetricLanes.tsx';
import CompareControl from '../common/CompareControl.tsx';
import HourlyTable from '../common/HourlyTable.tsx';
import Segmented from '../common/Segmented.tsx';
import Loading from '../common/Loading.tsx';
import { DayIcon } from '../common/Icons.tsx';
import { fmt, monthName, shortDate, toZoned, windName, zone } from '../util/weather.tsx';

// Must match MAX_PAST_RANGE in backend/src/main.rs (11 × 366 days).
const MAX_YEARS = 11;
const MAX_DAYS = MAX_YEARS * 366;
const PRESETS = ['24 h', '3 days', '7 days', '30 days', 'Custom'] as const;
type Preset = typeof PRESETS[number];
const PRESET_HOURS: Record<Exclude<Preset, 'Custom'>, number> = { '24 h': 24, '3 days': 72, '7 days': 168, '30 days': 720 };
const COMPARE_OPTIONS = [
    { value: 'none', label: 'None' },
    { value: 'previous', label: 'Previous period' },
    { value: 'year', label: 'Same dates last year' },
    { value: 'date', label: 'Pick a date…' },
] as const;
type CompareWith = typeof COMPARE_OPTIONS[number]['value'];

interface Range { start: Temporal.Instant; end: Temporal.Instant }

const toInput = (instant: Temporal.Instant) =>
    instant.toZonedDateTimeISO(zone).toPlainDateTime().round({ smallestUnit: 'minute', roundingMode: 'trunc' }).toString({ smallestUnit: 'minute' });

const fromInput = (value: string): Temporal.Instant | null => {
    try {
        return Temporal.PlainDateTime.from(value).toZonedDateTime(zone).toInstant();
    } catch {
        return null;
    }
};

/** How dates in a range are labelled: a weekday is enough within a week,
 * and once it spans years, every date needs its year. */
const dateStyle = ({ start, end }: Range) => {
    const s = start.toZonedDateTimeISO(zone);
    const e = end.toZonedDateTimeISO(zone);
    const years = s.year !== e.year;
    const date = (z: Temporal.ZonedDateTime) => years ? `${z.day} ${monthName(z.month)} ${z.year}` : shortDate(z);
    const day = (z: Temporal.ZonedDateTime) => years || s.until(e).total('days') > 7 ? date(z) : shortDate(z).split(' ')[0];
    return { s, e, date, day };
};

const hhmm = (z: Temporal.ZonedDateTime) => `${String(z.hour).padStart(2, '0')}:${String(z.minute).padStart(2, '0')}`;

const rangeLabel = (range: Range) => {
    const { s, e, date } = dateStyle(range);
    return `${date(s)}, ${hhmm(s)} – ${date(e)}, ${hhmm(e)} · hourly`;
};

const at = (range: Range, record?: HourRecord) => {
    if (!record) return '';
    // Label the hour by its start: the row is stamped with its end.
    const z = toZoned(record.time).subtract({ hours: 1 });
    return `${dateStyle(range).day(z)} ${String(z.hour).padStart(2, '0')}:00`;
};

const extreme = (records: HourRecord[], pick: (r: HourRecord) => number | undefined, dir: 1 | -1) => {
    let best: HourRecord | undefined;
    for (const r of records) {
        const v = pick(r);
        if (v == null) continue;
        if (!best || (v - (pick(best) as number)) * dir > 0) best = r;
    }
    return best;
};

interface DaySummary { date: Temporal.PlainDate; hi?: number; lo?: number; rain: number }

const byDay = (records: HourRecord[]): DaySummary[] => {
    const days = new Map<string, DaySummary>();
    for (const r of records) {
        // Rows are stamped with the end of their hour, so the hour ending at
        // midnight belongs to the day before.
        const date = toZoned(r.time).subtract({ hours: 1 }).toPlainDate();
        const key = date.toString();
        const day = days.get(key) ?? { date, rain: 0 };
        const hi = r.tempcmax ?? r.tempc;
        const lo = r.tempcmin ?? r.tempc;
        if (hi != null) day.hi = Math.max(day.hi ?? -Infinity, hi);
        if (lo != null) day.lo = Math.min(day.lo ?? Infinity, lo);
        day.rain += r.totalrainmm ?? 0;
        days.set(key, day);
    }
    return [...days.values()];
};

const presetRange = (preset: Exclude<Preset, 'Custom'>, now: Temporal.Instant): Range =>
    ({ start: now.subtract({ hours: PRESET_HOURS[preset] }), end: now });

const PastTab: React.FC<{ now: Temporal.Instant }> = ({ now }) => {
    const [preset, setPreset] = useState<Preset>('3 days');
    // Presets end at `now` and roll forward as the page refreshes; a custom range stays put.
    const [custom, setCustom] = useState<Range>(() => presetRange('3 days', now));
    const range = preset === 'Custom' ? custom : presetRange(preset, now);
    const [draft, setDraft] = useState(() => ({ start: toInput(range.start), end: toInput(range.end) }));
    const [view, setView] = useState<'Chart' | 'Table'>('Chart');
    const [compareWith, setCompareWith] = useState<CompareWith>('none');
    const [picked, setPicked] = useState(() => Temporal.Now.plainDateISO(zone).subtract({ days: 7 }));

    const draftStart = fromInput(draft.start);
    const draftEnd = fromInput(draft.end);
    const draftError = !draftStart || !draftEnd
        ? 'Enter a start and end'
        : Temporal.Instant.compare(draftStart, draftEnd) >= 0
            ? 'The start must be before the end'
            : Temporal.Instant.compare(draftEnd, draftStart.add({ hours: MAX_DAYS * 24 })) > 0
                ? `Pick ${MAX_YEARS} years or fewer`
                : null;

    const choosePreset = (next: Preset) => {
        if (next === 'Custom' && preset !== 'Custom') {
            // Start the custom range from whatever is on screen.
            setCustom(range);
            setDraft({ start: toInput(range.start), end: toInput(range.end) });
        }
        setPreset(next);
    };
    const editDraft = (field: 'start' | 'end', value: string) => {
        choosePreset('Custom');
        setDraft(d => ({ ...d, [field]: value }));
    };
    const shownDraft = preset === 'Custom' ? draft : { start: toInput(range.start), end: toInput(range.end) };

    // Keep showing the old data while a preset refreshes; show loading when the range itself changes.
    const result = loadPastDataForRange(range.start, range.end, preset === 'Custom' ? `custom|${range.start.toString()}` : preset);
    const records = useMemo(() => (result.loading ? [] : result.value), [result]);

    const start = floorHour(range.start);
    const slots = Math.max(2, slotsUntil(start, range.end));
    const lengthHours = range.end.since(range.start).total('hours');
    const rangeStartDate = range.start.toZonedDateTimeISO(zone).toPlainDate();
    const shift = (i: Temporal.Instant) => {
        switch (compareWith) {
            case 'previous': return i.subtract({ hours: Math.round(lengthHours) });
            case 'year': return i.toZonedDateTimeISO(zone).subtract({ years: 1 }).toInstant();
            // The same length of time, starting on the picked date at the range's start time.
            case 'date': return i.toZonedDateTimeISO(zone).subtract({ days: picked.until(rangeStartDate).days }).toInstant();
            default: return i;
        }
    };
    const comparing = compareWith !== 'none';
    const comparison = useOptionalPast(
        comparing ? { start: shift(range.start), end: shift(range.end) } : null,
        `${compareWith}|${picked.toString()}|${preset}`,
    );
    const compareLabel = compareWith === 'date'
        ? `From ${shortDate(picked)}`
        : COMPARE_OPTIONS.find(o => o.value === compareWith)?.label ?? '';

    const { date, day } = dateStyle(range);
    const labels = Array.from({ length: slots }, (_, i) => {
        const t = slotTime(start, i);
        return `${date(t)}, ${String(t.hour).padStart(2, '0')}:00`;
    });
    const dayStarts = labels.map((_, i) => i).filter(i => i === 0 || slotTime(start, i).hour === 0);
    const every = Math.ceil(dayStarts.length / 8);
    const ticks = dayStarts.filter((_, n) => n % every === 0).map(index => {
        const t = slotTime(start, index);
        return { index, label: index === 0 && t.hour !== 0 ? `${day(t)} ${String(t.hour).padStart(2, '0')}:00` : date(t) };
    });

    const days = byDay(records);
    const lowOf = (r: HourRecord) => r.tempcmin ?? r.tempc;
    const highOf = (r: HourRecord) => r.tempcmax ?? r.tempc;
    const uvOf = (r: HourRecord) => r.uvmax ?? r.uv;
    const low = extreme(records, lowOf, -1);
    const high = extreme(records, highOf, 1);
    const gust = extreme(records, r => r.windgustkph, 1);
    const uvPeak = extreme(records, uvOf, 1);
    const humid = records.filter(r => r.humidity != null);
    const rainTotal = records.reduce((sum, r) => sum + (r.totalrainmm ?? 0), 0);
    const rainyDays = days.filter(d => d.rain >= 0.2).length;
    const summary = [
        { label: 'Low', value: low ? `${fmt(lowOf(low))}°` : '--', note: at(range, low) },
        { label: 'High', value: high ? `${fmt(highOf(high))}°` : '--', note: at(range, high) },
        { label: 'Rain', value: `${fmt(rainTotal)} mm`, note: `${rainyDays} rainy day${rainyDays === 1 ? '' : 's'}` },
        { label: 'Strongest gust', value: gust ? `${fmt(gust.windgustkph, 0)} kph` : '--', note: gust ? `${at(range, gust)} · ${windName(gust.winddir)}` : '' },
        { label: 'Humidity', value: humid.length ? `${fmt(humid.reduce((s, r) => s + (r.humidity as number), 0) / humid.length, 0)}%` : '--', note: 'average' },
        { label: 'UV peak', value: uvPeak ? fmt(uvOf(uvPeak), 0) : '--', note: at(range, uvPeak) },
    ];

    return (
        <>
            <section className="page-head">
                <div>
                    <h1 className="page-title">Past weather</h1>
                    <p className="page-sub">{rangeLabel(range)}</p>
                </div>
                <div className="controls">
                    <Segmented label="Range" options={PRESETS} value={preset} onChange={choosePreset} />
                    <label className="field">From
                        <input type="datetime-local" className="input" value={shownDraft.start} aria-invalid={preset === 'Custom' && !!draftError}
                            onChange={e => editDraft('start', e.target.value)} />
                    </label>
                    <label className="field">To
                        <input type="datetime-local" className="input" value={shownDraft.end} aria-invalid={preset === 'Custom' && !!draftError}
                            onChange={e => editDraft('end', e.target.value)} />
                    </label>
                    {preset === 'Custom' && (
                        <button type="button" className="btn" disabled={!!draftError} title={draftError ?? undefined}
                            onClick={() => draftStart && draftEnd && setCustom({ start: draftStart, end: draftEnd })}>
                            Show
                        </button>
                    )}
                </div>
            </section>
            {preset === 'Custom' && draftError && <p className="muted" role="status" style={{ marginTop: -20 }}>{draftError}</p>}

            {result.loading ? <Loading label="Loading past weather" /> : (
                <>
                    {days.length > 0 && days.length <= 14 && (
                        <section className="day-cards" aria-label="Days in range">
                            {days.map(day => (
                                <div key={day.date.toString()} className="day-card">
                                    <DayIcon rainy={day.rain >= 0.2} />
                                    <div style={{ flex: 1, minWidth: 0 }}>
                                        <div className="day-card__name">{shortDate(day.date)}</div>
                                        <div className="muted" style={{ fontSize: 13 }}>{day.rain >= 0.2 ? `${fmt(day.rain)} mm rain` : 'Dry'}</div>
                                    </div>
                                    <div className="num day-card__temps">
                                        <span className="day-card__hi">{fmt(day.hi)}°</span>
                                        <span className="muted">{fmt(day.lo)}°</span>
                                    </div>
                                </div>
                            ))}
                        </section>
                    )}

                    <dl className="summary" aria-label="Summary of the period">
                        {summary.map(item => (
                            <div key={item.label}>
                                <dt>{item.label}</dt>
                                <dd>{item.value}</dd>
                                <div className="summary__note">{item.note}</div>
                            </div>
                        ))}
                    </dl>

                    <section aria-labelledby="hourly-title">
                        <div className="section-head">
                            <h2 id="hourly-title" className="section-title">Hour by hour</h2>
                            <div className="controls" style={{ alignItems: 'center' }}>
                                <CompareControl
                                    options={COMPARE_OPTIONS}
                                    value={compareWith}
                                    onChange={setCompareWith}
                                    dateOption="date"
                                    picked={picked}
                                    onPick={setPicked}
                                    maxDate={rangeStartDate.subtract({ days: 1 })}
                                />
                                <Segmented label="View" options={['Chart', 'Table'] as const} value={view} onChange={setView} />
                            </div>
                        </div>
                        {view === 'Chart' ? (
                            <MetricLanes
                                records={records}
                                start={start}
                                labels={labels}
                                ticks={ticks}
                                nights={nightBands(records, start, slots)}
                                summary="range"
                                comparison={comparing ? { records: comparison.value, start: shift(start), label: compareLabel, phrase: compareWith === 'date' ? `the period from ${shortDate(picked)}` : undefined, loading: comparison.loading } : null}
                            />
                        ) : (
                            <HourlyTable records={records} title="Hourly · drag or scroll sideways" />
                        )}
                    </section>
                </>
            )}
        </>
    );
};

export default PastTab;
