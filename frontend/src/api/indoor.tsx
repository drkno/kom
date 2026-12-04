import type { HourRecord, TodayData } from './types.tsx';

/**
 * One indoor sensor ("room"). Today there's a single source (the console's
 * built-in sensor). A future source only needs to be added to
 * INDOOR_SOURCES below: every view lists rooms from here rather than
 * reading `tempinc` / `humidityin` directly.
 */
export interface IndoorSource {
    id: string;
    /** Shown only when there's more than one room. */
    name: string;
    current: (today: TodayData) => IndoorReading;
    hourly: {
        temp: (record: HourRecord) => number | undefined;
        feels?: (record: HourRecord) => number | undefined;
        humidity?: (record: HourRecord) => number | undefined;
    };
}

export interface IndoorReading {
    temp?: number;
    feels?: number;
    humidity?: number;
    min?: number;
    max?: number;
}

export const INDOOR_SOURCES: IndoorSource[] = [
    {
        id: 'main',
        name: 'Inside',
        current: today => ({
            temp: today.tempinc,
            feels: today.feelslikein,
            humidity: today.humidityin,
            min: today.mintempin,
            max: today.maxtempin,
        }),
        hourly: {
            temp: record => record.tempinc,
            feels: record => record.feelslikein,
            humidity: record => record.humidityin,
        },
    },
];

/** A distinct colour per room for charts, starting with the existing grey. */
export const INDOOR_COLOURS = ['var(--c-inside)', '#8B5CF6', '#0EA5A4', '#D946EF'];

export const indoorLabel = (source: IndoorSource): string =>
    INDOOR_SOURCES.length > 1 ? `Inside · ${source.name}` : 'Inside';
