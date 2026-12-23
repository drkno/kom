import React, { useState } from 'react';
import { Temporal } from 'temporal-polyfill';
import { loadPastDataForRange, useOptionalPast, type TodayData } from '../api';
import { floorHour, floorMinutes, nightBands, slotTime } from '../api/series.tsx';
import ConditionCards from './ConditionCards.tsx';
import MetricLanes, { type LaneSizes } from '../common/MetricLanes.tsx';
import HourlyTable from '../common/HourlyTable.tsx';
import Segmented from '../common/Segmented.tsx';
import Loading from '../common/Loading.tsx';
import CompareControl from '../common/CompareControl.tsx';
import { fmt, shortDate, zone } from '../util/weather.tsx';

/** Minutes each point on the chart covers. The table stays hourly. */
const STEP = 10;
/** A day of windows, the last being the unfinished one up to now. */
const SLOTS = (24 * 60) / STEP + 1;
/** Clock-hour ticks this close to "Now" (in slots) would overlap it. */
const TICK_CLEARANCE = 120 / STEP;
const hhmm = (t: Temporal.ZonedDateTime) => `${String(t.hour).padStart(2, '0')}:${String(t.minute).padStart(2, '0')}`;
const COMPARE_OPTIONS = [
    { value: 'none', label: 'None' },
    { value: 'yesterday', label: 'Yesterday' },
    { value: 'week', label: 'Last week' },
    { value: 'year', label: 'Last year' },
    { value: 'date', label: 'Pick a date…' },
] as const;
type CompareWith = typeof COMPARE_OPTIONS[number]['value'];

const shiftBack = (instant: Temporal.Instant, option: Exclude<CompareWith, 'none'>, picked: Temporal.PlainDate, today: Temporal.PlainDate): Temporal.Instant => {
    const zoned = instant.toZonedDateTimeISO(zone);
    switch (option) {
        case 'yesterday': return zoned.subtract({ days: 1 }).toInstant();
        case 'week': return zoned.subtract({ days: 7 }).toInstant();
        case 'year': return zoned.subtract({ years: 1 }).toInstant();
        case 'date': return zoned.subtract({ days: picked.until(today).days }).toInstant();
    }
};

const TodayTab: React.FC<{ today: TodayData; now: Temporal.Instant }> = ({ today, now }) => {
    const [view, setView] = useState<'Chart' | 'Table'>('Chart');
    const [compareWith, setCompareWith] = useState<CompareWith>('none');
    const [picked, setPicked] = useState(() => Temporal.Now.plainDateISO(zone).subtract({ days: 2 }));
    const [sizes, setSizes] = useState<LaneSizes>({});

    // The last 24 hours in STEP-minute windows, the final slot being the
    // unfinished one up to `now`; moves forward as the page refreshes.
    // Slot i is the window ending at start + i steps, so the last one ends
    // at the end of the window holding `now`.
    const span = { start: floorMinutes(now, STEP).subtract({ minutes: (SLOTS - 2) * STEP }), end: now };
    const todayDate = now.toZonedDateTimeISO(zone).toPlainDate();
    const past = loadPastDataForRange(span.start, span.end, 'last24', STEP);
    // The table reads hours, so it has its own query, made only when shown.
    const hourly = useOptionalPast(
        view === 'Table' ? { start: floorHour(now).subtract({ hours: 23 }), end: now } : null,
        'last24-hourly',
    );
    const comparing = compareWith !== 'none';
    const comparisonStart = comparing ? shiftBack(span.start, compareWith, picked, todayDate) : span.start;
    const comparison = useOptionalPast(
        comparing ? { start: comparisonStart, end: shiftBack(span.end, compareWith, picked, todayDate) } : null,
        `${compareWith}|${picked.toString()}`,
        STEP,
    );

    const records = past.loading ? [] : past.value;
    // Rain gets the tall chart whenever any fell in the window, following the
    // refreshes until the viewer sizes it themselves.
    const rained = records.some(r => (r.totalrainmm ?? 0) > 0);
    const labels = Array.from({ length: SLOTS }, (_, i) => {
        if (i === SLOTS - 1) return 'Now';
        const t = slotTime(span.start, i, STEP);
        return t.toPlainDate().equals(todayDate) ? hhmm(t) : `Yesterday ${hhmm(t)}`;
    });
    // Every six clock hours, then "Now".
    const ticks = labels.flatMap((_, index) => {
        const t = slotTime(span.start, index, STEP);
        return index < SLOTS - 1 - TICK_CLEARANCE && t.minute === 0 && t.hour % 6 === 0 ? [{ index, label: hhmm(t) }] : [];
    }).concat([{ index: SLOTS - 1, label: 'Now' }]);
    const compareLabel = compareWith === 'date'
        ? shortDate(picked)
        : COMPARE_OPTIONS.find(o => o.value === compareWith)?.label ?? '';

    return (
        <>
            {past.loading ? <Loading label="Loading the last 24 hours" /> : <ConditionCards today={today} records={records} />}

            <section aria-labelledby="last24-title">
                <div className="section-head">
                    <h2 id="last24-title" className="section-title">Last 24 hours</h2>
                    <div className="controls" style={{ alignItems: 'center' }}>
                        <CompareControl
                            options={COMPARE_OPTIONS}
                            value={compareWith}
                            onChange={setCompareWith}
                            dateOption="date"
                            picked={picked}
                            onPick={setPicked}
                            maxDate={todayDate.subtract({ days: 1 })}
                        />
                        <Segmented label="View" options={['Chart', 'Table'] as const} value={view} onChange={setView} />
                    </div>
                </div>
                {past.loading ? <Loading /> : view === 'Chart' ? (
                    <MetricLanes
                        records={records}
                        start={span.start}
                        step={STEP}
                        labels={labels}
                        ticks={ticks}
                        nights={nightBands(records, span.start, SLOTS, STEP)}
                        summary="now"
                        comparison={comparing ? { records: comparison.value, start: comparisonStart, label: compareLabel, phrase: compareWith === 'date' ? shortDate(picked) : undefined, loading: comparison.loading } : null}
                        headline={{ rain: `${fmt(today.totalrainmm ?? 0)} mm today` }}
                        sizes={sizes}
                        onSizesChange={setSizes}
                        autoSizes={{ rain: rained }}
                    />
                ) : hourly.value ? (
                    <HourlyTable records={hourly.value} highlightLast title="Hourly · drag or scroll sideways" />
                ) : <Loading />}
            </section>
        </>
    );
};

export default TodayTab;
