import { createContext, useContext } from 'react';

/** A location the server can show, for the picker. */
export interface LocationInfo { id: string; name: string }

/** What is shown for the selected location, from `/api/site`. */
export interface Site {
    /** The location's id; empty when the server shows its whole bucket. */
    id: string;
    /** Place name for the header; empty when not configured. */
    name: string;
    /** IANA zone the location's times and days are shown in. */
    timezone: string;
    /** Name of the weather station console's own indoor sensor. */
    indoorName: string;
    /** Extra indoor rooms that have reported recently, by name. */
    rooms: { name: string; humidity: boolean }[];
    /** Radar loop, or null when none is configured. */
    radar: { name: string } | null;
    /** Every location; the picker shows when there is more than one. */
    locations: LocationInfo[];
}

export const DEFAULT_SITE: Site = { id: '', name: '', timezone: '', indoorName: 'Inside', rooms: [], radar: null, locations: [] };

const MOCK_SITE: Site = {
    id: 'home',
    name: 'Local weather station',
    timezone: '',
    indoorName: 'Inside',
    rooms: [{ name: 'Living room', humidity: false }],
    radar: { name: 'local' },
    locations: [{ id: 'home', name: 'Local weather station' }],
};

const STORAGE_KEY = 'kom.location';
const PARAM = 'location';

/** The location every API call is for; set once by `loadSite`. */
let currentLocation = '';

/** A same-origin API URL for the current location. */
export const apiUrl = (path: string, params: Record<string, string> = {}): string => {
    const url = new URL(path, window.location.origin);
    for (const [key, value] of Object.entries(params)) url.searchParams.set(key, value);
    if (currentLocation) url.searchParams.set(PARAM, currentLocation);
    return url.toString();
};

/** The location asked for: `?location=` (shareable links), else the last one picked. */
const requestedLocation = (): string => {
    const fromUrl = new URLSearchParams(window.location.search).get(PARAM);
    if (fromUrl) return fromUrl;
    try {
        return localStorage.getItem(STORAGE_KEY) ?? '';
    } catch {
        return '';
    }
};

const fetchSite = async (location: string): Promise<Site> => {
    const url = new URL('/api/site', window.location.origin);
    if (location) url.searchParams.set(PARAM, location);
    const res = await fetch(url.toString());
    if (!res.ok) throw new Error(`Site request failed: ${res.status}`);
    return { ...DEFAULT_SITE, ...(await res.json()) };
};

/**
 * Loads the selected location's settings. Without them the page still works,
 * just with no place name, extra rooms or radar; in development it falls
 * back to a mock.
 */
export const loadSite = async (): Promise<Site> => {
    const requested = requestedLocation();
    try {
        let site: Site;
        try {
            site = await fetchSite(requested);
        } catch (error) {
            // A remembered location may since have been removed: use the default.
            if (!requested) throw error;
            site = await fetchSite('');
        }
        currentLocation = site.id;
        return site;
    } catch (error) {
        console.error('Error loading site settings:', error);
        return import.meta.env.DEV ? MOCK_SITE : DEFAULT_SITE;
    }
};

/** Switches location: remembered for next time, then the page reloads for it. */
export const chooseLocation = (id: string): void => {
    try {
        localStorage.setItem(STORAGE_KEY, id);
    } catch {
        // Private browsing: the URL still carries the choice.
    }
    const url = new URL(window.location.href);
    url.searchParams.set(PARAM, id);
    window.location.assign(url.toString());
};

export const SiteContext = createContext<Site>(DEFAULT_SITE);

export const useSite = (): Site => useContext(SiteContext);
