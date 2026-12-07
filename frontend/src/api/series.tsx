import { Temporal } from 'temporal-polyfill';
import type { HourRecord } from './types.tsx';
import { zone } from '../util/weather.tsx';

export type Series = (number | null)[];

/**
 * Places hourly records into fixed slots, one per hour from `start`, so
 * charts share an x-axis and gaps in the data stay gaps (null). Slot `i` is
 * the hour ending at `start + i` hours: records are stamped with the end of
 * their hour, and the unfinished latest hour with the time it was asked for,
 * so that one rounds up into the hour it belongs to.
 */
export const toSlots = (
    records: HourRecord[],
    start: Temporal.Instant,
    slots: number,
    pick: (record: HourRecord) => number | undefined,
): Series => {
    const result: Series = new Array(slots).fill(null);
    for (const record of records) {
        const index = slotIndex(Temporal.Instant.from(record.time), start);
        const value = pick(record);
        if (index >= 0 && index < slots && typeof value === 'number' && !Number.isNaN(value)) {
            result[index] = value;
        }
    }
    return result;
};

/** Slot of the hour ending at (or, for the unfinished hour, partway to) `time`. */
export const slotIndex = (time: Temporal.Instant, start: Temporal.Instant): number =>
    Math.ceil(time.since(start).total('hours') - 1e-9);

/** Number of slots from `start` that reach the hour containing `end`. */
export const slotsUntil = (start: Temporal.Instant, end: Temporal.Instant): number =>
    slotIndex(end, start) + 1;

/** End of the hour (zoned) that a slot represents. */
export const slotTime = (start: Temporal.Instant, index: number): Temporal.ZonedDateTime =>
    start.add({ hours: index }).toZonedDateTimeISO(zone);

/** Start of the hour containing `instant`. */
export const floorHour = (instant: Temporal.Instant): Temporal.Instant =>
    instant.toZonedDateTimeISO(zone).round({ smallestUnit: 'hour', roundingMode: 'floor' }).toInstant();

/**
 * Night bands as [from, to] fractions of the chart, from solar radiation
 * where we have it, falling back to clock hours.
 */
export const nightBands = (records: HourRecord[], start: Temporal.Instant, slots: number): [number, number][] => {
    const solar = toSlots(records, start, slots, r => r.solarradiation);
    const dark = solar.map((value, index) => {
        if (value != null) {
            return value < 5;
        }
        const hour = slotTime(start, index).hour;
        return hour < 6 || hour >= 19;
    });
    const bands: [number, number][] = [];
    const last = Math.max(1, slots - 1);
    let from: number | null = null;
    dark.forEach((isDark, index) => {
        if (isDark && from === null) {
            from = index;
        } else if (!isDark && from !== null) {
            bands.push([Math.max(0, from - 0.5) / last, Math.min(last, index - 0.5) / last]);
            from = null;
        }
    });
    if (from !== null) {
        bands.push([Math.max(0, (from as number) - 0.5) / last, 1]);
    }
    return bands;
};

const valid = (series: Series): number[] => series.filter((v): v is number => v != null);

export const seriesMin = (series: Series) => { const v = valid(series); return v.length ? Math.min(...v) : null; };
export const seriesMax = (series: Series) => { const v = valid(series); return v.length ? Math.max(...v) : null; };
export const seriesSum = (series: Series) => valid(series).reduce((a, b) => a + b, 0);
export const seriesMean = (series: Series) => { const v = valid(series); return v.length ? v.reduce((a, b) => a + b, 0) / v.length : null; };
export const lastValue = (series: Series): number | null => {
    for (let i = series.length - 1; i >= 0; i--) {
        if (series[i] != null) return series[i];
    }
    return null;
};
