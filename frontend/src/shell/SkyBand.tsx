import React from 'react';
import { NavLink } from 'react-router';
import { useTheme } from '../theme.tsx';
import { ThemeIcon, WeatherGlyph } from '../common/Icons.tsx';
import { conditionFor, fmt, type Scene } from '../util/weather.tsx';
import type { TodayData } from '../api';
import { useIndoorSources } from '../api/indoor.tsx';
import { chooseLocation, useSite } from '../api/site.tsx';

const STARS = Array.from({ length: 14 }, (_, i) => ({
    left: `${(i * 37 + 11) % 97}%`,
    top: `${(i * 53 + 7) % 70}%`,
    animationDuration: `${2 + (i % 4)}s`,
    animationDelay: `${(i % 5) * 0.4}s`,
}));

const SceneBackdrop: React.FC<{ scene: Scene }> = ({ scene }) => (
    <div className="scene" aria-hidden="true">
        {scene === 'sunny' && <div className="scene__glow" />}
        {scene === 'cloudy' && (
            <div className="scene__clouds">
                <div className="scene__cloud" style={{ left: '55%', top: 40, width: 320, height: 90 }} />
                <div className="scene__cloud" style={{ left: '68%', top: 120, width: 260, height: 70, opacity: 0.8 }} />
                <div className="scene__cloud" style={{ left: '20%', top: 70, width: 220, height: 60, opacity: 0.6 }} />
            </div>
        )}
        {scene === 'rain' && <div className="scene__rain" />}
        {scene === 'night' && STARS.map(style => <div key={`${style.left}-${style.top}`} className="scene__star" style={style} />)}
        {(scene === 'sunrise' || scene === 'sunset') && <div className="scene__horizon" />}
    </div>
);

const TABS = [
    { to: '/', label: 'Today' },
    { to: '/past', label: 'Past' },
    { to: '/radar', label: 'Radar' },
    { to: '/stats', label: 'Stats' },
];

const TopBar: React.FC = () => {
    const { theme, toggle } = useTheme();
    const site = useSite();
    const tabs = TABS.filter(tab => tab.to !== '/radar' || site.radar);
    const dark = theme === 'dark';
    return (
        <header className="topbar">
            <NavLink to="/" className="brand">KOM<small>Knox of Meteorology</small></NavLink>
            {site.locations.length > 1 && (
                <select
                    className="location-picker"
                    aria-label="Location"
                    value={site.id}
                    onChange={event => chooseLocation(event.target.value)}
                >
                    {site.locations.map(location => <option key={location.id} value={location.id}>{location.name}</option>)}
                </select>
            )}
            <nav className="nav" aria-label="Sections">
                {tabs.map(tab => <NavLink key={tab.to} to={tab.to} end={tab.to === '/'}>{tab.label}</NavLink>)}
            </nav>
            <button type="button" className="icon-btn" onClick={toggle} aria-label={dark ? 'Switch to light mode' : 'Switch to dark mode'}>
                <ThemeIcon dark={dark} />
            </button>
        </header>
    );
};

/** Compact current conditions, shown in the band on every tab except Today. */
export const MiniNow: React.FC<{ today?: TodayData; scene: Scene }> = ({ today, scene }) => {
    const site = useSite();
    const sources = useIndoorSources();
    const inside = today ? sources[0]?.current(today).temp : undefined;
    return (
        <div className="mini-now">
            {site.name && <span style={{ opacity: 0.88 }}>{site.name}</span>}
            {today && (
                <span className="mini-now__temp">
                    <WeatherGlyph scene={scene} size={24} />
                    <span className="num">{fmt(today.tempc)}°</span>
                    <span style={{ opacity: 0.88 }}>
                        {conditionFor(scene)}{inside != null ? ` · Inside ${fmt(inside)}°` : ''}
                    </span>
                </span>
            )}
        </div>
    );
};

const SkyBand: React.FC<React.PropsWithChildren<{ scene: Scene }>> = ({ scene, children }) => (
    <div className="band" data-scene={scene}>
        <SceneBackdrop scene={scene} />
        <div className="band__inner">
            <TopBar />
            {children}
        </div>
    </div>
);

export default SkyBand;
