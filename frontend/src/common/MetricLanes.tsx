import React from 'react';
import type { Temporal } from 'temporal-polyfill';
import type { HourRecord } from '../api';
import { INDOOR_COLOURS, indoorLabel, useIndoorSources, type IndoorSource } from '../api/indoor.tsx';
import { lastValue, seriesMax, seriesMin, seriesSum, toSlots, type Series } from '../api/series.tsx';
import HoverChart, { type ChartLine, type ChartTick } from './HoverChart.tsx';
import { fmt, windName } from '../util/weather.tsx';

/** Outages this long or shorter are drawn through rather than as gaps; at
 * an hour a slot, no gap is short enough. */
const BRIDGE_MINUTES = 30;
const TALL = 190;
const SHORT = 64;

export type MetricKey = 'temp' | 'rain' | 'wind' | 'humidity' | 'uv' | 'solar';
/** Which lanes are drawn tall; a missing key falls back to the next default. */
export type LaneSizes = Partial<Record<MetricKey, boolean>>;

export interface Comparison {
    records: HourRecord[] | null;
    start: Temporal.Instant;
    /** Series name in the tooltip. */
    label: string;
    /** Follows "vs" in the change summary; defaults to the label in lower case. */
    phrase?: string;
    loading: boolean;
}

interface Props {
    records: HourRecord[];
    start: Temporal.Instant;
    /** Minutes each record (and slot) covers; an hour unless given. */
    step?: number;
    labels: string[];
    ticks: ChartTick[];
    nights: [number, number][];
    nowFrac?: number | null;
    /** 'now' shows the latest reading on each lane; 'range' shows the spread. */
    summary: 'now' | 'range';
    /** When set, every lane overlays the comparison series. */
    comparison: Comparison | null;
    /** Overrides for the value shown on a lane's right, e.g. today's rain total. */
    headline?: Partial<Record<MetricKey, string>>;
    /** Sizes the viewer picked; these win over everything else. */
    sizes: LaneSizes;
    onSizesChange: React.Dispatch<React.SetStateAction<LaneSizes>>;
    /** Sizes the data calls for, e.g. rain tall once it has rained. */
    autoSizes?: LaneSizes;
}

interface Metric {
    key: MetricKey;
    label: string;
    /** Name of the main series in the tooltip. */
    mainName: string;
    color: string;
    unit: string;
    places: number;
    tall?: boolean;
    zeroBase?: boolean;
    legend?: string;
    main: (r: HourRecord) => number | undefined;
    extras?: (sources: IndoorSource[], slot: (pick: (r: HourRecord) => number | undefined) => Series) => ChartLine[];
}

const indoorLines = (
    sources: IndoorSource[],
    slot: (pick: (r: HourRecord) => number | undefined) => Series,
    pickFor: (source: IndoorSource) => ((r: HourRecord) => number | undefined) | undefined,
    unit: string,
    places: number,
): ChartLine[] => sources.flatMap((source, i) => {
    const pick = pickFor(source);
    return pick ? [{
        name: indoorLabel(source, sources), color: INDOOR_COLOURS[i % INDOOR_COLOURS.length], unit, places,
        values: slot(pick), dash: '5 4', width: 1.5,
    }] : [];
});

const METRICS: Metric[] = [
    {
        key: 'temp', label: 'Temperature', mainName: 'Outside', color: 'var(--c-temp)', unit: '°', places: 1, tall: true,
        legend: 'Outside · feels like (dashed) · inside (dashed)',
        main: r => r.tempc,
        extras: (sources, slot) => [
            { name: 'Feels like', color: 'var(--c-feels)', unit: '°', places: 1, values: slot(r => r.feelslike), dash: '4 3', width: 1.5 },
            ...indoorLines(sources, slot, s => s.hourly.temp, '°', 1),
        ],
    },
    {
        key: 'rain', label: 'Rain', mainName: 'Rain', color: 'var(--c-rain)', unit: ' mm', places: 1, zeroBase: true,
        // A downpour's peak rate dwarfs the hour's total, so it has its own scale.
        legend: 'Rain · peak rate (dashed, left scale)',
        main: r => r.totalrainmm,
        extras: (_sources, slot) => [
            { name: 'Peak rate', color: 'var(--c-rain)', unit: ' mm/h', places: 1, values: slot(r => r.peakrainratemm), dash: '3 3', width: 1.5, ownScale: true },
        ],
    },
    {
        // Gusts, not the mean speed, are what wind feels like: on a gusty
        // day the speed keeps dropping back towards calm between them.
        key: 'wind', label: 'Wind', mainName: 'Typical gust', color: 'var(--c-wind)', unit: ' kph', places: 0, zeroBase: true,
        legend: 'Typical gust · speed (dotted) · peak gust (dashed)',
        main: r => r.windgustmeankph,
        extras: (_sources, slot) => [
            { name: 'Speed', color: 'var(--c-wind)', unit: ' kph', places: 0, values: slot(r => r.windspeedkph), dash: '1 2', width: 1.25 },
            { name: 'Peak gust', color: 'var(--c-wind)', unit: ' kph', places: 0, values: slot(r => r.windgustkph), dash: '3 3', width: 1.25 },
        ],
    },
    {
        key: 'humidity', label: 'Humidity', mainName: 'Outside', color: 'var(--c-humidity)', unit: '%', places: 0,
        legend: 'Outside · inside (dashed)',
        main: r => r.humidity,
        extras: (sources, slot) => indoorLines(sources, slot, s => s.hourly.humidity, '%', 0),
    },
    { key: 'uv', label: 'UV index', mainName: 'UV index', color: 'var(--c-uv)', unit: '', places: 0, zeroBase: true, main: r => r.uv },
    { key: 'solar', label: 'Solar', mainName: 'Solar', color: 'var(--c-solar)', unit: ' W/m²', places: 0, zeroBase: true, main: r => r.solarradiation },
];

const MetricLanes: React.FC<Props> = ({
    records, start, step = 60, labels, ticks, nights, nowFrac, summary, comparison, headline = {}, sizes, onSizesChange, autoSizes = {},
}) => {
    const sources = useIndoorSources();
    const slots = labels.length;
    const slot = (pick: (r: HourRecord) => number | undefined) => toSlots(records, start, slots, pick, step);
    const latestWindDir = [...records].reverse().find(r => r.winddir != null)?.winddir;

    return (
        <div>
            {METRICS.map((metric, index) => {
                const main = slot(metric.main);
                const compareSeries = comparison?.records
                    ? toSlots(comparison.records, comparison.start, slots, metric.main, step)
                    : null;

                const lines: ChartLine[] = [
                    { name: metric.mainName, color: metric.color, unit: metric.unit, places: metric.places, values: main, area: true, width: 2.5 },
                    ...(metric.extras?.(sources, slot) ?? []),
                ];
                if (compareSeries && comparison) {
                    lines.push({ name: comparison.label, color: 'var(--cmp-line)', unit: metric.unit, places: metric.places, values: compareSeries, dash: '2 3', width: 2 });
                }

                const latest = lastValue(main);
                let value: string;
                if (headline[metric.key]) {
                    value = headline[metric.key] as string;
                } else if (summary === 'now') {
                    value = latest == null ? '--' : `${fmt(latest, metric.places)}${metric.unit}`;
                    // The main line is the typical gust, not the speed.
                    if (metric.key === 'wind' && latest != null) value += ` gusts ${windName(latestWindDir)}`;
                } else if (metric.key === 'rain') {
                    value = `${fmt(seriesSum(main), 1)} mm total`;
                } else {
                    const lo = seriesMin(main);
                    const hi = seriesMax(main);
                    value = lo == null || hi == null ? '--' : `${fmt(lo, metric.places)}–${fmt(hi, metric.places)}${metric.unit}`;
                }

                let delta: string | null = null;
                const phrase = comparison ? comparison.phrase ?? comparison.label.toLowerCase() : '';
                if (comparison) {
                    if (comparison.loading && !compareSeries) {
                        delta = 'Loading…';
                    } else if (compareSeries) {
                        let i = main.length - 1;
                        while (i >= 0 && (main[i] == null || compareSeries[i] == null)) i--;
                        if (i < 0) {
                            delta = `No data for ${phrase}`;
                        } else {
                            const d = (main[i] as number) - (compareSeries[i] as number);
                            const rounded = Number(d.toFixed(metric.places));
                            const arrow = rounded > 0 ? '▲' : rounded < 0 ? '▼' : '=';
                            delta = `${arrow} ${fmt(Math.abs(rounded), metric.places)}${metric.unit} vs ${phrase}`;
                        }
                    }
                }

                const tall = sizes[metric.key] ?? autoSizes[metric.key] ?? metric.tall ?? false;

                return (
                    <section key={metric.key} className="lane" aria-label={metric.label}>
                        <div className="lane__head">
                            <div style={{ display: 'flex', flexWrap: 'wrap', alignItems: 'center', gap: '6px 14px' }}>
                                <h3 className="lane__name">
                                    <button
                                        type="button"
                                        className="lane__toggle"
                                        aria-expanded={tall}
                                        title={tall ? 'Make this chart shorter' : 'Make this chart taller'}
                                        onClick={() => onSizesChange(current => ({ ...current, [metric.key]: !tall }))}
                                    >
                                        <span className="lane__swatch" style={{ background: metric.color }} />
                                        {metric.label}
                                        <svg className="lane__chevron" width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
                                            <path d="M2 3.5 5 6.5 8 3.5" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
                                        </svg>
                                    </button>
                                </h3>
                                {metric.legend && <span className="lane__legend">{metric.legend}</span>}
                            </div>
                            <div className="lane__right">
                                {delta && <span className="lane__delta">{delta}</span>}
                                <span className="lane__now">{value}</span>
                            </div>
                        </div>
                        <HoverChart
                            lines={lines}
                            labels={labels}
                            ticks={index === 0 || index === METRICS.length - 1 ? ticks : undefined}
                            nights={nights}
                            nowFrac={nowFrac}
                            height={tall ? TALL : SHORT}
                            zeroBase={metric.zeroBase}
                            ariaLabel={`${metric.label} chart`}
                            bridge={Math.floor(BRIDGE_MINUTES / step)}
                        />
                    </section>
                );
            })}
        </div>
    );
};

export default MetricLanes;
