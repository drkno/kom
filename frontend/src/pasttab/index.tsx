import React, { useMemo, useState } from 'react';
import { Temporal } from 'temporal-polyfill';
import { loadPastDataForRange, useOptionalPast, type HourRecord } from '../api';
import { floorHour, nightBands, slotTime } from '../api/series.tsx';
import MetricLanes, { type MetricKey } from '../common/MetricLanes.tsx';
import HourlyTable from '../common/HourlyTable.tsx';
import Segmented from '../common/Segmented.tsx';
import Loading from '../common/Loading.tsx';
import { DayIcon } from '../common/Icons.tsx';
import { fmt, shortDate, toZoned, windName, zone } from '../util/weather.tsx';

// Must match MAX_PAST_RANGE in backend/src/main.rs.
const MAX_DAYS = 92;
const PRESETS = ['24 h', '3 days', '7 days', '30 days', 'Custom'] as const;
type Preset = typeof PRESETS[number];
const PRESET_HOURS: Record<Exclude<Preset, 'Custom'>, number> = { '24 h': 24, '3 days': 72, '7 days': 168, '30 days': 720 };
const COMPARE_OPTIONS = ['Previous period', 'Same dates last year'] as const;
type CompareOption = typeof COMPARE_OPTIONS[number];

interface Range { start: Temporal.Instant; end: Temporal.Instant }

const toInput = (instant: Temporal.Instant) =>
    instant.toZonedDateTimeISO(zone).toPlainDateTime().round({ smallestUnit: 'minute' }).toString({ smallestUnit: 'minute' });

const fromInput = (value: string): Temporal.Instant | null => {
    try {
        return Temporal.PlainDateTime.from(value).toZonedDateTime(zone).toInstant();
    } catch {
        return null;
    }
};

const rangeLabel = ({ start, end }: Range) => {
    const s = start.toZonedDateTimeISO(zone);
    const e = end.toZonedDateTimeISO(zone);
    const time = (z: Temporal.ZonedDateTime) => `${String(z.hour).padStart(2, '0')}:${String(z.minute).padStart(2, '0')}`;
    return `${shortDate(s)}, ${time(s)} – ${shortDate(e)}, ${time(e)} · hourly`;
};

const at = (record?: HourRecord) => {
    if (!record) return '';
    const z = toZoned(record.time);
    return `${shortDate(z).split(' ')[0]} ${String(z.hour).padStart(2, '0')}:00`;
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
        const date = toZoned(r.time).toPlainDate();
        const key = date.toString();
        const day = days.get(key) ?? { date, rain: 0 };
        if (r.tempc != null) {
            day.hi = Math.max(day.hi ?? -Infinity, r.tempc);
            day.lo = Math.min(day.lo ?? Infinity, r.tempc);
        }
        day.rain += r.totalrainmm ?? 0;
        days.set(key, day);
    }
    return [...days.values()];
};

const PastTab: React.FC = () => {
    const [preset, setPreset] = useState<Preset>('3 days');
    const [range, setRange] = useState<Range>(() => {
        const end = Temporal.Now.instant();
        return { start: end.subtract({ hours: 72 }), end };
    });
    const [draft, setDraft] = useState(() => ({ start: toInput(range.start), end: toInput(range.end) }));
    const [view, setView] = useState<'Chart' | 'Table'>('Chart');
    const [compareWith, setCompareWith] = useState<CompareOption>('Previous period');
    const [compared, setCompared] = useState<ReadonlySet<MetricKey>>(() => new Set());

    const draftStart = fromInput(draft.start);
    const draftEnd = fromInput(draft.end);
    const draftError = !draftStart || !draftEnd
        ? 'Enter a start and end'
        : Temporal.Instant.compare(draftStart, draftEnd) >= 0
            ? 'The start must be before the end'
            : Temporal.Instant.compare(draftEnd, draftStart.add({ hours: MAX_DAYS * 24 })) > 0
                ? `Pick ${MAX_DAYS} days or fewer`
                : null;

    const applyRange = (next: Range) => {
        setRange(next);
        setDraft({ start: toInput(next.start), end: toInput(next.end) });
    };

    const choosePreset = (next: Preset) => {
        setPreset(next);
        if (next !== 'Custom') {
            const end = Temporal.Now.instant();
            applyRange({ start: end.subtract({ hours: PRESET_HOURS[next] }), end });
        }
    };

    const result = loadPastDataForRange(range.start, range.end);
    const records = useMemo(() => (result.loading ? [] : result.value), [result]);

    const start = floorHour(range.start);
    const slots = Math.max(2, Math.round(floorHour(range.end).since(start).total('hours')) + 1);
    const lengthHours = range.end.since(range.start).total('hours');
    const shift = (i: Temporal.Instant) => compareWith === 'Previous period'
        ? i.subtract({ hours: Math.round(lengthHours) })
        : i.toZonedDateTimeISO(zone).subtract({ years: 1 }).toInstant();
    const comparison = useOptionalPast(compared.size > 0 ? { start: shift(range.start), end: shift(range.end) } : null);

    const labels = Array.from({ length: slots }, (_, i) => {
        const t = slotTime(start, i);
        return `${shortDate(t)}, ${String(t.hour).padStart(2, '0')}:00`;
    });
    const dayStarts = labels.map((_, i) => i).filter(i => i === 0 || slotTime(start, i).hour === 0);
    const every = Math.ceil(dayStarts.length / 8);
    const ticks = dayStarts.filter((_, n) => n % every === 0).map(index => {
        const t = slotTime(start, index);
        return { index, label: index === 0 && t.hour !== 0 ? `${shortDate(t).split(' ')[0]} ${String(t.hour).padStart(2, '0')}:00` : shortDate(t) };
    });

    const days = byDay(records);
    const low = extreme(records, r => r.tempc, -1);
    const high = extreme(records, r => r.tempc, 1);
    const gust = extreme(records, r => r.windgustkph, 1);
    const uvPeak = extreme(records, r => r.uv, 1);
    const humid = records.filter(r => r.humidity != null);
    const rainTotal = records.reduce((sum, r) => sum + (r.totalrainmm ?? 0), 0);
    const rainyDays = days.filter(d => d.rain >= 0.2).length;
    const summary = [
        { label: 'Low', value: low ? `${fmt(low.tempc)}°` : '--', note: at(low) },
        { label: 'High', value: high ? `${fmt(high.tempc)}°` : '--', note: at(high) },
        { label: 'Rain', value: `${fmt(rainTotal)} mm`, note: `${rainyDays} rainy day${rainyDays === 1 ? '' : 's'}` },
        { label: 'Strongest gust', value: gust ? `${fmt(gust.windgustkph, 0)} kph` : '--', note: gust ? `${at(gust)} · ${windName(gust.winddir)}` : '' },
        { label: 'Humidity', value: humid.length ? `${fmt(humid.reduce((s, r) => s + (r.humidity as number), 0) / humid.length, 0)}%` : '--', note: 'average' },
        { label: 'UV peak', value: uvPeak ? fmt(uvPeak.uv, 0) : '--', note: at(uvPeak) },
    ];

    const toggleCompare = (key: MetricKey) => setCompared(prev => {
        const next = new Set(prev);
        if (next.has(key)) next.delete(key); else next.add(key);
        return next;
    });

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
                        <input type="datetime-local" className="input" value={draft.start} aria-invalid={!!draftError}
                            onChange={e => { setPreset('Custom'); setDraft(d => ({ ...d, start: e.target.value })); }} />
                    </label>
                    <label className="field">To
                        <input type="datetime-local" className="input" value={draft.end} aria-invalid={!!draftError}
                            onChange={e => { setPreset('Custom'); setDraft(d => ({ ...d, end: e.target.value })); }} />
                    </label>
                    {preset === 'Custom' && (
                        <button type="button" className="btn" disabled={!!draftError} title={draftError ?? undefined}
                            onClick={() => draftStart && draftEnd && applyRange({ start: draftStart, end: draftEnd })}>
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
                                    <div className="num" style={{ fontSize: 18, textAlign: 'right' }}>
                                        <span className="day-card__hi">{fmt(day.hi)}°</span> <span className="muted">{fmt(day.lo)}°</span>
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
                                <label className="field field--inline">
                                    Compare with
                                    <select className="input" value={compareWith} onChange={e => setCompareWith(e.target.value as CompareOption)} style={{ fontSize: 13, minHeight: 36 }}>
                                        {COMPARE_OPTIONS.map(o => <option key={o}>{o}</option>)}
                                    </select>
                                </label>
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
                                comparison={{ records: comparison.value, start: shift(start), label: compareWith, loading: comparison.loading }}
                                compared={compared}
                                onToggleCompare={toggleCompare}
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
