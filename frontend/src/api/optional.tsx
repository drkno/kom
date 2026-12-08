import { useEffect, useState } from 'react';
import type { Temporal } from 'temporal-polyfill';
import type { HourRecord } from './types.tsx';
import { fetchPastRecords } from './past.tsx';

export interface Range {
    start: Temporal.Instant;
    end: Temporal.Instant;
}

type State =
    | { key: string; staleKey?: string; status: 'ready'; value: HourRecord[] }
    | { key: string; staleKey?: string; status: 'error' };

/**
 * Loads hourly records for a range, or nothing when `range` is null. Used
 * for comparison series, which are only fetched once comparing is turned on.
 * With a matching `staleKey` the previous series stays visible while a
 * refreshed range loads.
 */
export const useOptionalPast = (range: Range | null, staleKey?: string, step = 60): { loading: boolean; value: HourRecord[] | null } => {
    const key = range ? `${range.start.toString()}|${range.end.toString()}|${step}` : '';
    const [state, setState] = useState<State | null>(null);

    useEffect(() => {
        if (!range) {
            return;
        }
        const controller = new AbortController();
        fetchPastRecords(range.start, range.end, controller.signal, step)
            .then(value => setState({ key, staleKey, status: 'ready', value }))
            .catch(error => {
                if (!controller.signal.aborted) {
                    console.error('Error loading comparison data:', error);
                    setState({ key, staleKey, status: 'error' });
                }
            });
        return () => controller.abort();
        // `key` captures the range; the object itself changes every render.
        // eslint-disable-next-line react-hooks/exhaustive-deps, react-x/exhaustive-deps
    }, [key]);

    if (!range) {
        return { loading: false, value: null };
    }
    if (!state || state.key !== key) {
        const stale = state && staleKey !== undefined && state.staleKey === staleKey && state.status === 'ready' ? state.value : null;
        return { loading: true, value: stale };
    }
    return { loading: false, value: state.status === 'ready' ? state.value : [] };
};
