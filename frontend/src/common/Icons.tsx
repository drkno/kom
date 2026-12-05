import React from 'react';
import type { Scene } from '../util/weather.tsx';

/** Arrow pointing the way the wind is blowing (meteorological direction is where it comes FROM). */
export const WindArrow: React.FC<{ direction?: number; size?: number }> = ({ direction, size = 14 }) => (
    <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true" style={{ transform: `rotate(${((direction ?? 0) + 180) % 360}deg)`, flex: 'none' }}>
        <path d="M12 3l6 16-6-4-6 4z" fill="currentColor" />
    </svg>
);

const CLOUD = 'M14 34h20a8 8 0 0 0 0-16 11 11 0 0 0-21 3 6.5 6.5 0 0 0 1 13z';

/** Large weather glyph for the sky band. The sun's rays turn slowly. */
export const WeatherGlyph: React.FC<{ scene: Scene; size?: number }> = ({ scene, size = 72 }) => (
    <svg width={size} height={size} viewBox="0 0 48 48" aria-hidden="true" style={{ flex: 'none' }}>
        {(scene === 'sunny' || scene === 'sunrise' || scene === 'sunset') && (
            <>
                <g className="spin-slow" stroke="#FFD166" strokeWidth={2.5} strokeLinecap="round">
                    <path d="M24 3v6M24 39v6M3 24h6M39 24h6M9.2 9.2l4.2 4.2M34.6 34.6l4.2 4.2M9.2 38.8l4.2-4.2M34.6 13.4l4.2-4.2" />
                </g>
                <circle cx={24} cy={24} r={9} fill="#FFD166" />
            </>
        )}
        {scene === 'cloudy' && <path d={CLOUD} fill="#FFFFFF" opacity={0.92} />}
        {scene === 'rain' && (
            <>
                <path d={CLOUD} transform="translate(0 -6)" fill="#FFFFFF" opacity={0.92} />
                <path d="M17 33l-2 6M25 33l-2 6M33 33l-2 6" stroke="#9CC8FF" strokeWidth={2.5} strokeLinecap="round" />
            </>
        )}
        {scene === 'night' && <path d="M33 31A13 13 0 0 1 20 11a13 13 0 1 0 13 20z" fill="#F4EBC3" />}
    </svg>
);

/** Small day-summary icon used on Past's day cards. */
export const DayIcon: React.FC<{ rainy: boolean }> = ({ rainy }) => (
    <svg width={40} height={40} viewBox="0 0 48 48" aria-hidden="true" style={{ flex: 'none' }}>
        {rainy ? (
            <>
                <path d={CLOUD} transform="translate(0 -4)" style={{ fill: 'var(--muted)' }} />
                <path d="M17 36l-2 6M25 36l-2 6M33 36l-2 6" stroke="var(--c-rain)" strokeWidth={2.5} strokeLinecap="round" />
            </>
        ) : (
            <>
                <circle cx={24} cy={24} r={9} fill="#F6C343" />
                <path d="M24 4v6M24 38v6M4 24h6M38 24h6M10 10l4 4M34 34l4 4M10 38l4-4M34 14l4-4" stroke="#F6C343" strokeWidth={3} strokeLinecap="round" />
            </>
        )}
    </svg>
);

export const ThemeIcon: React.FC<{ dark: boolean }> = ({ dark }) => (
    <svg width={18} height={18} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.6} aria-hidden="true">
        {dark
            ? <><circle cx={12} cy={12} r={4} /><path d="M12 2v2M12 20v2M2 12h2M20 12h2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" /></>
            : <path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z" />}
    </svg>
);

export const RainDrop: React.FC = () => (
    <svg width={15} height={15} viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3c4 5 6 8.5 6 11a6 6 0 0 1-12 0c0-2.5 2-6 6-11z" fill="#9CC8FF" /></svg>
);
