import { Temporal } from 'temporal-polyfill';
import type { HourRecord } from './types.tsx';
import { zone } from '../util/weather.tsx';

export type Series = (number | null)[];

/**
 * Places records into fixed slots, one per window of `step` minutes (an
 * hour unless given) from `start`, so charts share an x-axis and gaps in the
 * data stay gaps (null). Slot `i` is the window ending at `start + i` steps:
 * records are stamped with the end of their window, and the unfinished
 * latest one with the time it was asked for, so that one rounds up into the
 * window it belongs to.
 */
export const toSlots = (
    records: HourRecord[],
    start: Temporal.Instant,
    slots: number,
    pick: (record: HourRecord) => number | undefined,
    step = 60,
): Series => {
    const result: Series = new Array(slots).fill(null);
    for (const record of records) {
        const index = slotIndex(Temporal.Instant.from(record.time), start, step);
        const value = pick(record);
        if (index >= 0 && index < slots && typeof value === 'number' && !Number.isNaN(value)) {
            result[index] = value;
        }
    }
    return result;
};

/** Slot of the `step`-minute window ending at (or, for the unfinished one, partway to) `time`. */
export const slotIndex = (time: Temporal.Instant, start: Temporal.Instant, step = 60): number =>
    Math.ceil(time.since(start).total('minutes') / step - 1e-9);

/** Number of slots from `start` that reach the `step`-minute window containing `end`. */
export const slotsUntil = (start: Temporal.Instant, end: Temporal.Instant, step = 60): number =>
    slotIndex(end, start, step) + 1;

/** End of the `step`-minute window (zoned) that a slot represents. */
export const slotTime = (start: Temporal.Instant, index: number, step = 60): Temporal.ZonedDateTime =>
    start.add({ minutes: index * step }).toZonedDateTimeISO(zone);

/** Start of the hour containing `instant`. */
export const floorHour = (instant: Temporal.Instant): Temporal.Instant =>
    instant.toZonedDateTimeISO(zone).round({ smallestUnit: 'hour', roundingMode: 'floor' }).toInstant();

/** Start of the local `step`-minute window containing `instant`; `step` divides an hour and is less than one. */
export const floorMinutes = (instant: Temporal.Instant, step: number): Temporal.Instant =>
    instant.toZonedDateTimeISO(zone).round({ smallestUnit: 'minute', roundingIncrement: step, roundingMode: 'floor' }).toInstant();

/**
 * Night bands as [from, to] fractions of the chart, from solar radiation
 * where we have it, falling back to clock hours.
 */
export const nightBands = (records: HourRecord[], start: Temporal.Instant, slots: number, step = 60): [number, number][] => {
    const solar = toSlots(records, start, slots, r => r.solarradiation, step);
    const dark = solar.map((value, index) => {
        if (value != null) {
            return value < 5;
        }
        const hour = slotTime(start, index, step).hour;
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
