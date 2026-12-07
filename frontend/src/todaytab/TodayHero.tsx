import React from 'react';
import type { TodayData } from '../api';
import { WeatherGlyph, WindArrow, RainDrop } from '../common/Icons.tsx';
import { dewPoint } from '../util';
import { conditionFor, fmt, uvLevel, windName, zone, type Scene } from '../util/weather.tsx';
import { useSite } from '../api/site.tsx';

const dateLine = (iso: string) => {
    try {
        return new Intl.DateTimeFormat('en-AU', { weekday: 'short', day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit', hour12: false, timeZone: zone })
            .format(new Date(iso));
    } catch {
        return '';
    }
};

const TodayHero: React.FC<{ today: TodayData; scene: Scene }> = ({ today, scene }) => {
    const site = useSite();
    const uv = uvLevel(today.uv);
    const rain = today.totalrainmm ?? 0;
    const stats = [
        { label: 'Low / High', value: `${fmt(today.mintemp)}° / ${fmt(today.maxtemp)}°` },
        { label: 'Wind', value: <>{fmt(today.windspeedkph, 0)} kph {windName(today.winddir)}<WindArrow direction={today.winddir} size={16} /></> },
        { label: 'Gusts', value: `${fmt(today.windgustkph, 0)} kph` },
        { label: 'Humidity', value: `${fmt(today.humidity, 0)}%` },
        { label: 'Dew point', value: `${dewPoint(today.tempc, today.humidity)}°` },
        { label: 'Solar', value: `${fmt(today.solarradiation, 0)} W/m²` },
    ];

    const raining = (today.rainratemm ?? 0) > 0;
    const rainFirst = raining || rain > 0;
    const uvPill = (
        <span className="pill">
            <span className="pill__dot" style={{ background: uv.colour }} />
            UV {fmt(today.uv, 0)} · {uv.label} · peak {fmt(today.maxuv, 0)}
        </span>
    );
    const rainPill = (
        <span className="pill">
            <RainDrop />
            {rain > 0 ? `${fmt(rain)} mm since midnight` : 'No rain since midnight'}
            {raining && ` · ${fmt(today.rainratemm)} mm/h now`}
        </span>
    );

    return (
        <>
            <section className="hero" aria-label="Current conditions">
                <div className="hero__place">{[site.name, dateLine(today.time)].filter(Boolean).join(' · ')}</div>
                <div className="hero__main">
                    <div className="hero__temp">{fmt(today.tempc)}°</div>
                    <div className="hero__cond">
                        <WeatherGlyph scene={scene} />
                        <div>
                            <div className="hero__cond-name">{conditionFor(scene)}</div>
                            <div className="hero__feels">Feels like {fmt(today.feelslike)}°</div>
                        </div>
                    </div>
                </div>
                <div className="pills">
                    {/* Once it has rained today, rain is the more useful pill. */}
                    {rainFirst ? <>{rainPill}{uvPill}</> : <>{uvPill}{rainPill}</>}
                </div>
            </section>
            <dl className="band-stats">
                {stats.map(stat => (
                    <div key={stat.label}>
                        <dt>{stat.label}</dt>
                        <dd>{stat.value}</dd>
                    </div>
                ))}
            </dl>
        </>
    );
};

export default TodayHero;
