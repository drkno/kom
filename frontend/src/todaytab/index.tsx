import React, { useState } from 'react';
import { Temporal } from 'temporal-polyfill';
import { loadPastDataForRange, useOptionalPast, type TodayData } from '../api';
import { floorHour, nightBands, slotTime } from '../api/series.tsx';
import ConditionCards from './ConditionCards.tsx';
import MetricLanes, { type MetricKey } from '../common/MetricLanes.tsx';
import HourlyTable from '../common/HourlyTable.tsx';
import Segmented from '../common/Segmented.tsx';
import Loading from '../common/Loading.tsx';
import { fmt, shortDate, zone } from '../util/weather.tsx';

const SLOTS = 25;
const COMPARE_OPTIONS = ['Yesterday', 'Last week', 'Last year', 'Pick a date'] as const;
type CompareOption = typeof COMPARE_OPTIONS[number];

const shiftBack = (instant: Temporal.Instant, option: CompareOption, picked: Temporal.PlainDate): Temporal.Instant => {
    const zoned = instant.toZonedDateTimeISO(zone);
    switch (option) {
        case 'Yesterday': return zoned.subtract({ days: 1 }).toInstant();
        case 'Last week': return zoned.subtract({ days: 7 }).toInstant();
        case 'Last year': return zoned.subtract({ years: 1 }).toInstant();
        case 'Pick a date': {
            const days = picked.until(Temporal.Now.plainDateISO(zone)).total('days');
            return zoned.subtract({ days }).toInstant();
        }
    }
};

const TodayTab: React.FC<{ today: TodayData }> = ({ today }) => {
    // Fixed for the lifetime of the page view so the request isn't repeated.
    const [span] = useState(() => {
        const end = Temporal.Now.instant();
        return { start: floorHour(end).subtract({ hours: SLOTS - 1 }), end };
    });
    const [view, setView] = useState<'Chart' | 'Table'>('Chart');
    const [compareWith, setCompareWith] = useState<CompareOption>('Yesterday');
    const [picked, setPicked] = useState(() => Temporal.Now.plainDateISO(zone).subtract({ days: 2 }));
    const [compared, setCompared] = useState<ReadonlySet<MetricKey>>(() => new Set());

    const past = loadPastDataForRange(span.start, span.end);
    const comparisonStart = shiftBack(span.start, compareWith, picked);
    const comparison = useOptionalPast(compared.size > 0
        ? { start: comparisonStart, end: shiftBack(span.end, compareWith, picked) }
        : null);

    const toggleCompare = (key: MetricKey) => setCompared(prev => {
        const next = new Set(prev);
        if (next.has(key)) next.delete(key); else next.add(key);
        return next;
    });

    const records = past.loading ? [] : past.value;
    const todayDate = Temporal.Now.plainDateISO(zone);
    const labels = Array.from({ length: SLOTS }, (_, i) => {
        if (i === SLOTS - 1) return 'Now';
        const t = slotTime(span.start, i);
        const hour = `${String(t.hour).padStart(2, '0')}:00`;
        return t.toPlainDate().equals(todayDate) ? hour : `Yesterday ${hour}`;
    });
    const ticks = [0, 6, 12, 18].map(index => ({ index, label: `${String(slotTime(span.start, index).hour).padStart(2, '0')}:00` }))
        .concat([{ index: SLOTS - 1, label: 'Now' }]);
    const compareLabel = compareWith === 'Pick a date' ? shortDate(picked) : compareWith;

    return (
        <>
            {past.loading ? <Loading label="Loading the last 24 hours" /> : <ConditionCards today={today} records={records} />}

            <section aria-labelledby="last24-title">
                <div className="section-head">
                    <h2 id="last24-title" className="section-title">Last 24 hours</h2>
                    <div className="controls" style={{ alignItems: 'center' }}>
                        <label className="field field--inline">
                            Compare with
                            <select className="input" value={compareWith} onChange={e => setCompareWith(e.target.value as CompareOption)} style={{ fontSize: 13, minHeight: 36 }}>
                                {COMPARE_OPTIONS.map(o => <option key={o}>{o === 'Pick a date' ? 'Pick a date…' : o}</option>)}
                            </select>
                        </label>
                        {compareWith === 'Pick a date' && (
                            <label className="field field--inline">
                                <span className="visually-hidden">Comparison date</span>
                                <input
                                    type="date"
                                    className="input"
                                    value={picked.toString()}
                                    max={todayDate.subtract({ days: 1 }).toString()}
                                    onChange={e => { try { setPicked(Temporal.PlainDate.from(e.target.value)); } catch { /* ignore partial input */ } }}
                                    style={{ fontSize: 13, minHeight: 36 }}
                                />
                            </label>
                        )}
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
                        comparison={{ records: comparison.value, start: comparisonStart, label: compareLabel, loading: comparison.loading }}
                        compared={compared}
                        onToggleCompare={toggleCompare}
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
