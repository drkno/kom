import { Temporal } from 'temporal-polyfill';
import type { TodayData } from '../api';
import { getTimeOfDayPeriod } from './derive.tsx';

/** Zone times and days are shown in: the location's, else the browser's. */
export let zone: string = Temporal.Now.timeZoneId();

/** Called once at startup, before the first render. */
export const setZone = (timezone: string): void => {
    if (!timezone) return;
    try {
        Temporal.Now.instant().toZonedDateTimeISO(timezone);
        zone = timezone;
    } catch {
        console.error(`Unknown time zone ${timezone}; showing times in ${zone}`);
    }
};

const COMPASS = ['N', 'NE', 'E', 'SE', 'S', 'SW', 'W', 'NW'];
const COMPASS_LONG = ['north', 'north-east', 'east', 'south-east', 'south', 'south-west', 'west', 'north-west'];

const compassIndex = (degrees: number) => Math.round((((degrees % 360) + 360) % 360) / 45) % 8;

export const windName = (degrees?: number): string =>
    degrees == null ? '--' : COMPASS[compassIndex(degrees)];

export const windNameLong = (degrees?: number): string =>
    degrees == null ? '' : COMPASS_LONG[compassIndex(degrees)];

export interface UvLevel {
    label: string;
    colour: string;
    text: string;
}

export const uvLevel = (uv?: number): UvLevel => {
    const value = uv ?? 0;
    if (value < 3) return { label: 'Low', colour: '#3A9E4A', text: '#FFFFFF' };
    if (value < 6) return { label: 'Moderate', colour: '#E8B500', text: '#0B1B2B' };
    if (value < 8) return { label: 'High', colour: '#E8730C', text: '#FFFFFF' };
    if (value < 11) return { label: 'Very high', colour: '#D7301F', text: '#FFFFFF' };
    return { label: 'Extreme', colour: '#8E44AD', text: '#FFFFFF' };
};

/** Position (0-1) of a UV value on the 0-12+ scale drawn in the UV card. */
export const uvScalePosition = (uv?: number): number => Math.min(1, Math.max(0, (uv ?? 0) / 12));

export type Scene = 'sunny' | 'cloudy' | 'rain' | 'night' | 'sunrise' | 'sunset';

export const conditionFor = (scene: Scene): string => {
    switch (scene) {
        case 'rain': return 'Rain';
        case 'cloudy': return 'Overcast';
        case 'night': return 'Clear';
        default: return 'Mostly clear';
    }
};

/**
 * Picks the sky band's scene. Rain wins; otherwise the time of day sets
 * night, sunrise or sunset; during the day low solar radiation means cloud.
 */
export const sceneFor = (today?: TodayData): Scene => {
    if (!today) {
        return 'sunny';
    }
    if ((today.rainratemm ?? 0) > 0) {
        return 'rain';
    }
    const period = getTimeOfDayPeriod(today.sunrise, today.sunset);
    if (period === 'night') return 'night';
    if (period === 'dawn') return 'sunrise';
    if (period === 'dusk') return 'sunset';
    return (today.solarradiation ?? 0) < 100 ? 'cloudy' : 'sunny';
};

export const toZoned = (iso: string): Temporal.ZonedDateTime =>
    Temporal.Instant.from(iso).toZonedDateTimeISO(zone);

export const clock = (value?: string | Temporal.ZonedDateTime): string => {
    if (!value) {
        return '--';
    }
    const zoned = typeof value === 'string' ? toZoned(value) : value;
    return `${String(zoned.hour).padStart(2, '0')}:${String(zoned.minute).padStart(2, '0')}`;
};

const WEEKDAYS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

export const monthName = (month: number): string => MONTHS[month - 1];

export const shortDate = (zoned: Temporal.ZonedDateTime | Temporal.PlainDate): string =>
    `${WEEKDAYS[zoned.dayOfWeek - 1]} ${zoned.day} ${MONTHS[zoned.month - 1]}`;

export const weekday = (zoned: Temporal.ZonedDateTime | Temporal.PlainDate): string => WEEKDAYS[zoned.dayOfWeek - 1];

export const duration = (minutes: number): string => {
    const total = Math.max(0, Math.round(minutes));
    const hours = Math.floor(total / 60);
    const mins = total % 60;
    return hours > 0 ? `${hours}h ${String(mins).padStart(2, '0')}m` : `${mins}m`;
};

export const round1 = (value: number): number => Math.round(value * 10) / 10;

export const fmt = (value: number | null | undefined, places = 1): string =>
    value == null || Number.isNaN(value) ? '--' : value.toFixed(places);
