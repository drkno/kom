import { useEffect, useState } from 'react';
import type { LoadingOrValue } from './types.tsx';

interface State<T, R> {
    params: T | null;
    value: R | null;
    staleKey?: string;
}

/**
 * Loads data for `params`, refetching whenever they change. When `staleKey`
 * is given and matches the key of the last loaded value, that value keeps
 * being shown while the new one loads, so periodic refreshes don't flash a
 * loading state. Use a different key when a change should show loading.
 */
const useApi = <T, R>(
    params: T,
    defaultValue: R | null,
    mockValues: R,
    loadData: (loadParams: T) => Promise<R>,
    staleKey?: string,
): LoadingOrValue<R> => {
    const [state, setState] = useState<State<T, R>>({
        params: null,
        value: defaultValue,
    });

    const isCurrent = JSON.stringify(params) === JSON.stringify(state.params);

    useEffect(() => {
        if (isCurrent) {
            return;
        }
        let cancelled = false;
        (async () => {
            try {
                const data = await loadData(params);
                if (!cancelled) {
                    setState({ params, value: data, staleKey });
                }
            } catch (error) {
                console.error('Error loading data:', error);
                if (!cancelled && import.meta.env.DEV) {
                    setState({ params, value: mockValues, staleKey });
                }
            }
        })();
        return () => {
            cancelled = true;
        };
    }, [params, loadData, mockValues, isCurrent, staleKey]);

    const canShowStale = staleKey !== undefined && state.params !== null && state.staleKey === staleKey;
    if (state.value === null || (!isCurrent && !canShowStale)) {
        return { loading: true };
    }
    return { loading: false, value: state.value };
};

export default useApi;
