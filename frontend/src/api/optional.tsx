import { useEffect, useState } from 'react';
import { Temporal } from 'temporal-polyfill';
import type { HourRecord } from './types.tsx';
import { normaliseHourRecord } from './normalise.tsx';

export interface Range {
    start: Temporal.Instant;
    end: Temporal.Instant;
}

const fetchPast = async ({ start, end }: Range, signal: AbortSignal): Promise<HourRecord[]> => {
    const zone = Temporal.Now.timeZoneId();
    const url = new URL('/api/past', window.location.origin);
    url.searchParams.set('start', start.toZonedDateTimeISO(zone).toString({ timeZoneName: 'never' }));
    url.searchParams.set('end', end.toZonedDateTimeISO(zone).toString({ timeZoneName: 'never' }));
    const res = await fetch(url.toString(), { signal });
    if (!res.ok) {
        throw new Error(`Past data request failed: ${res.status}`);
    }
    return (await res.json()).map(normaliseHourRecord);
};

type State =
    | { key: string; status: 'ready'; value: HourRecord[] }
    | { key: string; status: 'error' };

/**
 * Loads hourly records for a range, or nothing when `range` is null. Used
 * for comparison series, which are only fetched once a chart asks for one.
 */
export const useOptionalPast = (range: Range | null): { loading: boolean; value: HourRecord[] | null } => {
    const key = range ? `${range.start.toString()}|${range.end.toString()}` : '';
    const [state, setState] = useState<State | null>(null);

    useEffect(() => {
        if (!range) {
            return;
        }
        const controller = new AbortController();
        fetchPast(range, controller.signal)
            .then(value => setState({ key, status: 'ready', value }))
            .catch(error => {
                if (!controller.signal.aborted) {
                    console.error('Error loading comparison data:', error);
                    setState({ key, status: 'error' });
                }
            });
        return () => controller.abort();
        // `key` captures the range; the object itself changes every render.
        // eslint-disable-next-line react-x/exhaustive-deps
    }, [key]);

    if (!range) {
        return { loading: false, value: null };
    }
    if (!state || state.key !== key) {
        return { loading: true, value: null };
    }
    return { loading: false, value: state.status === 'ready' ? state.value : [] };
};
