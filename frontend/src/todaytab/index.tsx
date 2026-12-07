import React, { useState } from 'react';
import { Temporal } from 'temporal-polyfill';
import { loadPastDataForRange, useOptionalPast, type TodayData } from '../api';
import { floorHour, nightBands, slotTime } from '../api/series.tsx';
import ConditionCards from './ConditionCards.tsx';
import MetricLanes from '../common/MetricLanes.tsx';
import HourlyTable from '../common/HourlyTable.tsx';
import Segmented from '../common/Segmented.tsx';
import Loading from '../common/Loading.tsx';
import CompareControl from '../common/CompareControl.tsx';
import { fmt, shortDate, zone } from '../util/weather.tsx';

const SLOTS = 25;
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

    // The last 24 hours, the final slot being the unfinished hour up to `now`;
    // moves forward as the page refreshes.
    const span = { start: floorHour(now).subtract({ hours: SLOTS - 2 }), end: now };
    const todayDate = now.toZonedDateTimeISO(zone).toPlainDate();
    const past = loadPastDataForRange(span.start, span.end, 'last24');
    const comparing = compareWith !== 'none';
    const comparisonStart = comparing ? shiftBack(span.start, compareWith, picked, todayDate) : span.start;
    const comparison = useOptionalPast(
        comparing ? { start: comparisonStart, end: shiftBack(span.end, compareWith, picked, todayDate) } : null,
        `${compareWith}|${picked.toString()}`,
    );

    const records = past.loading ? [] : past.value;
    const labels = Array.from({ length: SLOTS }, (_, i) => {
        if (i === SLOTS - 1) return 'Now';
        const t = slotTime(span.start, i);
        const hour = `${String(t.hour).padStart(2, '0')}:00`;
        return t.toPlainDate().equals(todayDate) ? hour : `Yesterday ${hour}`;
    });
    const ticks = [0, 6, 12, 18].map(index => ({ index, label: `${String(slotTime(span.start, index).hour).padStart(2, '0')}:00` }))
        .concat([{ index: SLOTS - 1, label: 'Now' }]);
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
                        labels={labels}
                        ticks={ticks}
                        nights={nightBands(records, span.start, SLOTS)}
                        summary="now"
                        comparison={comparing ? { records: comparison.value, start: comparisonStart, label: compareLabel, phrase: compareWith === 'date' ? shortDate(picked) : undefined, loading: comparison.loading } : null}
                        headline={{ rain: `${fmt(today.totalrainmm ?? 0)} mm today` }}
                    />
                ) : (
                    <HourlyTable records={records} highlightLast title="Hourly · drag or scroll sideways" />
                )}
            </section>
        </>
    );
};

export default TodayTab;
