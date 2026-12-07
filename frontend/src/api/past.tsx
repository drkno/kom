import { Temporal } from 'temporal-polyfill';
import type { LoadingOrValue, HourRecord } from './types.tsx';
import useApi from './useApi.tsx';
import { normaliseHourRecord } from './normalise.tsx';

const mockValuesForTesting: HourRecord[] = [
    {
        time: '2023-10-01T00:00:00Z',
        tempc: 20.1,
        tempinc: 33,
        humidity: 12.3,
        humidityin: 84.5,
        windspeedkph: 12.6,
        windgustkph: 13.6,
        winddir: 270.0,
        rainratemm: 2,
        totalrainmm: 2,
        uv: 5,
        rooms: { 'Living room': { tempc: 24 } },
    },
    {
        time: '2023-10-01T01:00:00Z',
        tempc: 19.8,
        tempinc: 32,
        humidity: 13.0,
        humidityin: 85.0,
        windspeedkph: 11.0,
        windgustkph: 12.0,
        winddir: 315.0,
        rainratemm: 1,
        totalrainmm: 3,
        uv: 4
    },
    {
        time: '2023-10-02T01:00:00Z',
        tempc: 19.8,
        tempinc: 32,
        humidity: 13.0,
        humidityin: 85.0,
        windspeedkph: 11.0,
        windgustkph: 12.0,
        winddir: 315.0,
        rainratemm: 1,
        totalrainmm: 3,
        uv: 4
    }
];

/**
 * Hourly records are stamped with the end of the hour they cover, and the API
 * uses its first row only as a baseline for rainfall. Asking for one extra
 * hour makes the first record returned land on `start`.
 */
export const fetchPastRecords = async (start: Temporal.Instant, end: Temporal.Instant, signal?: AbortSignal): Promise<HourRecord[]> => {
    const zone = Temporal.Now.timeZoneId();
    const url = new URL('/api/past', window.location.origin);
    url.searchParams.set('start', start.subtract({ hours: 1 }).toZonedDateTimeISO(zone).toString({ timeZoneName: 'never' }));
    url.searchParams.set('end', end.toZonedDateTimeISO(zone).toString({ timeZoneName: 'never' }));
    const res = await fetch(url.toString(), { signal });
    if (!res.ok) {
        throw new Error(`Past data request failed: ${res.status}`);
    }
    return (await res.json()).map(normaliseHourRecord);
};

/** `staleKey`: see useApi. */
const usePastApi = (valuesFrom: Temporal.Instant, valuesTo: Temporal.Instant, staleKey?: string): LoadingOrValue<HourRecord[]> =>
    useApi(
        { start: valuesFrom, end: valuesTo },
        [],
        mockValuesForTesting,
        async ({ start, end }) => fetchPastRecords(start, end),
        staleKey);

export default usePastApi;
