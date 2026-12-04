import { useCallback, useEffect, useSyncExternalStore } from 'react';

export type ThemePreference = 'light' | 'dark' | 'system';
export type ResolvedTheme = 'light' | 'dark';

const STORAGE_KEY = 'kom-theme';
const listeners = new Set<() => void>();
const media = typeof window !== 'undefined' ? window.matchMedia('(prefers-color-scheme: dark)') : null;

const readPreference = (): ThemePreference => {
    try {
        const saved = localStorage.getItem(STORAGE_KEY);
        if (saved === 'light' || saved === 'dark') {
            return saved;
        }
    } catch {
        // Storage can be unavailable (private mode, blocked cookies).
    }
    return 'system';
};

const resolve = (preference: ThemePreference): ResolvedTheme => {
    if (preference === 'system') {
        return media?.matches ? 'dark' : 'light';
    }
    return preference;
};

const notify = () => listeners.forEach(listener => listener());

const subscribe = (listener: () => void) => {
    listeners.add(listener);
    media?.addEventListener('change', notify);
    return () => {
        listeners.delete(listener);
        media?.removeEventListener('change', notify);
    };
};

const getSnapshot = (): ResolvedTheme => resolve(readPreference());

export const useTheme = () => {
    const theme = useSyncExternalStore(subscribe, getSnapshot, () => 'light' as ResolvedTheme);

    useEffect(() => {
        document.documentElement.setAttribute('data-theme', theme);
        document.querySelector('meta[name="theme-color"]')
            ?.setAttribute('content', theme === 'dark' ? '#0D131C' : '#1F5AA6');
    }, [theme]);

    const toggle = useCallback(() => {
        const next: ResolvedTheme = theme === 'dark' ? 'light' : 'dark';
        try {
            // Going back to what the system would pick anyway means
            // "follow the system" again, so future OS changes apply.
            if (next === resolve('system')) {
                localStorage.removeItem(STORAGE_KEY);
            } else {
                localStorage.setItem(STORAGE_KEY, next);
            }
        } catch {
            // Ignore: the toggle still works for this page view.
        }
        notify();
    }, [theme]);

    return { theme, toggle };
};
