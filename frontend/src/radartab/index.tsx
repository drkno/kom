import React, { useEffect, useState } from 'react';
import { Temporal } from 'temporal-polyfill';
import Loading from '../common/Loading.tsx';
import type { TodayData } from '../api';
import { clock, fmt, zone } from '../util/weather.tsx';
import { apiUrl } from '../api/site.tsx';

interface RadarManifest {
    background: string;
    overlays: string[];
    frames: string[];
}

// Approximates the Bureau's rain-rate colour scale, light to extreme.
const INTENSITY = ['#F5F5FF', '#B4B4FF', '#7878FF', '#1414FF', '#00D8C3', '#009690', '#FFFF00', '#FFAA00', '#FF4600', '#C80000', '#780000'];

const REFRESH_INTERVAL_MS = 3 * 60 * 1000;
const PLAYBACK_INTERVAL_MS = 600;

const imageUrl = (name: string): string => apiUrl(`/api/radar/image/${encodeURIComponent(name)}`);

/** IDR023.T.202609182304.png carries a UTC timestamp. */
const frameInstant = (name: string): Temporal.Instant | null => {
    const match = name.match(/\.T\.(\d{4})(\d{2})(\d{2})(\d{2})(\d{2})\.png$/);
    if (!match) return null;
    try {
        return Temporal.Instant.from(`${match[1]}-${match[2]}-${match[3]}T${match[4]}:${match[5]}:00Z`);
    } catch {
        return null;
    }
};

const frameLabel = (name: string): string => {
    const instant = frameInstant(name);
    return instant ? clock(instant.toZonedDateTimeISO(zone)) : name;
};

const PlayIcon: React.FC<{ playing: boolean }> = ({ playing }) => (
    <svg width={18} height={18} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
        <path d={playing ? 'M6 4h4v16H6zM14 4h4v16h-4z' : 'M7 4v16l13-8z'} />
    </svg>
);

const RadarTab: React.FC<{ today?: TodayData; radarName: string }> = ({ today, radarName }) => {
    const [manifest, setManifest] = useState<RadarManifest | null>(null);
    const [error, setError] = useState<string | null>(null);
    const [frameIndex, setFrameIndex] = useState(0);
    const [playing, setPlaying] = useState(true);

    useEffect(() => {
        let cancelled = false;
        const load = async () => {
            try {
                const res = await fetch(apiUrl('/api/radar'));
                if (!res.ok) throw new Error('Radar unavailable');
                const data: RadarManifest = await res.json();
                if (!cancelled) {
                    setManifest(data);
                    setError(null);
                }
            } catch {
                if (!cancelled) setError('Rain radar is temporarily unavailable.');
            }
        };
        void load();
        const interval = setInterval(load, REFRESH_INTERVAL_MS);
        return () => {
            cancelled = true;
            clearInterval(interval);
        };
    }, []);

    useEffect(() => {
        if (!playing || !manifest || manifest.frames.length === 0) return;
        const timer = setInterval(() => setFrameIndex(i => (i + 1) % manifest.frames.length), PLAYBACK_INTERVAL_MS);
        return () => clearInterval(timer);
    }, [playing, manifest]);

    const count = manifest?.frames.length ?? 0;
    const safeIndex = count > 0 ? frameIndex % count : 0;
    const currentFrame = manifest?.frames[safeIndex];
    const currentInstant = currentFrame ? frameInstant(currentFrame) : null;
    const minutesAgo = currentInstant ? Math.round(Temporal.Now.instant().since(currentInstant).total('minutes')) : null;
    const isLatest = count > 0 && safeIndex === count - 1;
    const topography = manifest?.overlays.find(o => o === 'topography');
    const locations = manifest?.overlays.find(o => o === 'locations');
    const step = (delta: number) => {
        setPlaying(false);
        setFrameIndex(i => ((i % count) + delta + count) % count);
    };

    return (
        <>
            <div className="radar">
                <section className="radar__main" aria-labelledby="radar-title">
                    <div className="section-head" style={{ marginBottom: 14, alignItems: 'baseline' }}>
                        <h1 id="radar-title" className="page-title">Rain radar</h1>
                        {radarName && <span className="muted" style={{ fontSize: 14 }}>{radarName}</span>}
                    </div>
                    {error ? <p className="alert" role="alert">{error}</p> : !manifest ? <Loading label="Loading radar" /> : (
                        <>
                            <div className="radar__view">
                                <img src={imageUrl(manifest.background)} alt="" />
                                {topography && <img src={imageUrl(topography)} alt="" />}
                                {currentFrame && <img src={imageUrl(currentFrame)} alt={`Rain radar at ${frameLabel(currentFrame)}`} />}
                                {locations && <img src={imageUrl(locations)} alt="" />}
                                {currentFrame && (
                                    <div className="radar__time num">
                                        <span style={{ width: 8, height: 8, borderRadius: '50%', background: isLatest ? '#3DD68C' : '#97A3B3' }} />
                                        {frameLabel(currentFrame)}
                                        {minutesAgo != null && <small>{minutesAgo <= 1 ? 'just now' : `${minutesAgo} min ago`}</small>}
                                    </div>
                                )}
                            </div>
                            {count > 0 && (
                                <div className="radar__controls">
                                    <button type="button" className="round" aria-label="Previous frame" onClick={() => step(-1)}>
                                        <svg width={16} height={16} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M7 5h2v14H7zM20 5v14L10 12z" /></svg>
                                    </button>
                                    <button type="button" className="round round--primary" aria-label={playing ? 'Pause' : 'Play'} onClick={() => setPlaying(p => !p)}>
                                        <PlayIcon playing={playing} />
                                    </button>
                                    <button type="button" className="round" aria-label="Next frame" onClick={() => step(1)}>
                                        <svg width={16} height={16} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M15 5h2v14h-2zM4 5v14l10-7z" /></svg>
                                    </button>
                                    <div className="radar__scrub">
                                        <label className="visually-hidden" htmlFor="radar-scrub">Radar frame</label>
                                        <input
                                            id="radar-scrub"
                                            type="range"
                                            min={0}
                                            max={Math.max(count - 1, 0)}
                                            step={1}
                                            value={safeIndex}
                                            aria-valuetext={currentFrame ? frameLabel(currentFrame) : undefined}
                                            onChange={e => { setPlaying(false); setFrameIndex(Number(e.target.value)); }}
                                        />
                                        <div className="radar__ticks" aria-hidden="true">
                                            {manifest.frames.map((frame, i) => (
                                                <span key={frame} className={i === safeIndex ? 'is-current' : undefined}>
                                                    {count <= 10 || i % 2 === 0 || i === safeIndex ? frameLabel(frame) : ''}
                                                </span>
                                            ))}
                                        </div>
                                    </div>
                                </div>
                            )}
                        </>
                    )}
                </section>

                <aside className="radar__side" style={{ paddingTop: 56 }}>
                    {today && (
                        <div className="side-card side-card--rain">
                            <h2 className="card-title" style={{ marginBottom: 6 }}>Rain at the station</h2>
                            <div className="num" style={{ fontSize: 30, color: 'var(--rain-fg)' }}>
                                {fmt(today.rainratemm ?? 0)} <span style={{ fontSize: 15 }}>mm/h</span>
                            </div>
                            <div className="muted" style={{ fontSize: 13, marginTop: 4 }}>{fmt(today.totalrainmm ?? 0)} mm since midnight</div>
                        </div>
                    )}
                    <div className="side-card">
                        <h2 className="card-title" style={{ marginBottom: 12 }}>Intensity</h2>
                        <div className="intensity" aria-hidden="true" style={{ gridTemplateColumns: `repeat(${INTENSITY.length}, minmax(0, 1fr))` }}>
                            {INTENSITY.map(c => <span key={c} style={{ background: c }} />)}
                        </div>
                        <div className="spread" style={{ fontSize: 12, marginTop: 6 }}><span>Light</span><span>Moderate</span><span>Heavy</span><span>Extreme</span></div>
                        <p className="muted" style={{ fontSize: 12, marginTop: 10 }}>Colours follow the Bureau of Meteorology's radar scale.</p>
                    </div>
                    <div className="side-card muted" style={{ fontSize: 13, lineHeight: 1.6 }}>
                        {count > 0 ? `${count} frames` : 'Frames'} from the {radarName ? `${radarName} ` : ''}radar. The loop refreshes every 3 minutes while this page is open.
                        <div style={{ marginTop: 8 }}>Source: Bureau of Meteorology</div>
                    </div>
                </aside>
            </div>
        </>
    );
};

export default RadarTab;
