import { useMemo } from 'react';
import type { HourRecord, TodayData } from './types.tsx';
import { useSite, type Site } from './site.tsx';

/**
 * One indoor sensor ("room"): the weather station console's own sensor,
 * plus every extra room the site reports (e.g. an air conditioner polled by
 * kom-ingest). Every view lists rooms from here rather than reading
 * `tempinc` / `rooms` directly.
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
    /** When the reading was taken, if it may lag the rest of the page. */
    time?: string;
}

export const buildIndoorSources = (site: Site): IndoorSource[] => [
    {
        id: 'console',
        name: site.indoorName,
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
    ...site.rooms.map((room): IndoorSource => ({
        id: `room:${room.name}`,
        name: room.name,
        current: today => {
            const reading = today.rooms?.[room.name];
            return {
                temp: reading?.tempc,
                humidity: room.humidity ? reading?.humidity : undefined,
                min: reading?.mintemp,
                max: reading?.maxtemp,
                time: reading?.time,
            };
        },
        hourly: {
            temp: record => record.rooms?.[room.name]?.tempc,
            ...(room.humidity ? { humidity: (record: HourRecord) => record.rooms?.[room.name]?.humidity } : {}),
        },
    })),
];

/** The site's indoor sources, stable between renders. */
export const useIndoorSources = (): IndoorSource[] => {
    const site = useSite();
    return useMemo(() => buildIndoorSources(site), [site]);
};

/** A distinct colour per room for charts, starting with the existing grey. */
export const INDOOR_COLOURS = ['var(--c-inside)', '#8B5CF6', '#0EA5A4', '#D946EF'];

export const indoorLabel = (source: IndoorSource, sources: IndoorSource[]): string =>
    sources.length > 1 && source.name !== 'Inside' ? `Inside · ${source.name}` : 'Inside';
