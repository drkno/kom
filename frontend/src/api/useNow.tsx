import { useEffect, useState } from 'react';
import { Temporal } from 'temporal-polyfill';

/** How often an open page refreshes its data. */
export const REFRESH_INTERVAL_MS = 5 * 60 * 1000;

/**
 * The current time, advanced every few minutes and whenever the page comes
 * back into view after being hidden for longer than that. Data hooks key off
 * it so a page left open keeps pace over the day. Between updates it is
 * stable, so it can be used in request parameters.
 */
const useNow = (intervalMs = REFRESH_INTERVAL_MS): Temporal.Instant => {
    const [now, setNow] = useState(() => Temporal.Now.instant());

    useEffect(() => {
        const update = () => setNow(Temporal.Now.instant());
        const timer = setInterval(() => {
            if (document.visibilityState === 'visible') update();
        }, intervalMs);
        const onVisible = () => {
            if (document.visibilityState !== 'visible') return;
            setNow(prev => {
                const current = Temporal.Now.instant();
                return current.since(prev).total('milliseconds') >= intervalMs ? current : prev;
            });
        };
        document.addEventListener('visibilitychange', onVisible);
        return () => {
            clearInterval(timer);
            document.removeEventListener('visibilitychange', onVisible);
        };
    }, [intervalMs]);

    return now;
};

export default useNow;
