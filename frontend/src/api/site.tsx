import { createContext, useContext } from 'react';

/** What this deployment shows, from `/api/site`. */
export interface Site {
    /** Place name for the header; empty when not configured. */
    name: string;
    /** Name of the weather station console's own indoor sensor. */
    indoorName: string;
    /** Extra indoor rooms that have reported recently, by name. */
    rooms: { name: string; humidity: boolean }[];
    /** Radar loop, or null when none is configured. */
    radar: { name: string } | null;
}

export const DEFAULT_SITE: Site = { name: '', indoorName: 'Inside', rooms: [], radar: null };

const MOCK_SITE: Site = {
    name: 'Local weather station',
    indoorName: 'Inside',
    rooms: [{ name: 'Living room', humidity: false }],
    radar: { name: 'local' },
};

/**
 * Loads the site settings. Without them the page still works, just with no
 * place name, extra rooms or radar; in development it falls back to a mock.
 */
export const loadSite = async (): Promise<Site> => {
    try {
        const res = await fetch('/api/site');
        if (!res.ok) throw new Error(`Site request failed: ${res.status}`);
        return { ...DEFAULT_SITE, ...(await res.json()) };
    } catch (error) {
        console.error('Error loading site settings:', error);
        return import.meta.env.DEV ? MOCK_SITE : DEFAULT_SITE;
    }
};

export const SiteContext = createContext<Site>(DEFAULT_SITE);

export const useSite = (): Site => useContext(SiteContext);
