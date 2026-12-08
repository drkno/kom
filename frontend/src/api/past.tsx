import { apiUrl } from './site.tsx';
import { zone } from '../util/weather.tsx';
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
        windgustmeankph: 12.9,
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
        windgustmeankph: 11.4,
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
        windgustmeankph: 11.4,
        winddir: 315.0,
        rainratemm: 1,
        totalrainmm: 3,
        uv: 4
    }
];

/**
 * Records cover windows of `step` minutes (an hour unless given), are stamped
 * with the end of the window they cover, and the API returns those ending
 * after the start it is given. Asking from a window early makes the first
 * record returned the window ending at `start`.
 */
export const fetchPastRecords = async (start: Temporal.Instant, end: Temporal.Instant, signal?: AbortSignal, step = 60): Promise<HourRecord[]> => {
    const url = apiUrl('/api/past', {
        start: start.subtract({ minutes: step }).toZonedDateTimeISO(zone).toString({ timeZoneName: 'never' }),
        end: end.toZonedDateTimeISO(zone).toString({ timeZoneName: 'never' }),
        ...(step === 60 ? {} : { step: String(step) }),
    });
    const res = await fetch(url, { signal });
    if (!res.ok) {
        throw new Error(`Past data request failed: ${res.status}`);
    }
    return (await res.json()).map(normaliseHourRecord);
};

/** `staleKey`: see useApi. `step`: window length in minutes. */
const usePastApi = (valuesFrom: Temporal.Instant, valuesTo: Temporal.Instant, staleKey?: string, step = 60): LoadingOrValue<HourRecord[]> =>
    useApi(
        { start: valuesFrom, end: valuesTo, step },
        [],
        mockValuesForTesting,
        async ({ start, end, step }) => fetchPastRecords(start, end, undefined, step),
        staleKey);

export default usePastApi;
