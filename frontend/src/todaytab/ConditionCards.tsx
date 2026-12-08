import React from 'react';
import { Temporal } from 'temporal-polyfill';
import type { HourRecord, TodayData } from '../api';
import { useIndoorSources } from '../api/indoor.tsx';
import { clock, duration, fmt, uvLevel, uvScalePosition, windName, windNameLong, zone } from '../util/weather.tsx';

/** "as of 13:05" when a room's last reading is well behind the station's. */
const staleness = (readingTime: string | undefined, stationTime: string): string | false => {
    if (!readingTime) return false;
    try {
        const lag = Temporal.Instant.from(stationTime).since(Temporal.Instant.from(readingTime)).total('minutes');
        return lag > 20 && `as of ${clock(readingTime)}`;
    } catch {
        return false;
    }
};

const InsideCard: React.FC<{ today: TodayData }> = ({ today }) => {
    const rooms = useIndoorSources().map(source => ({ source, reading: source.current(today) }));
    return (
        <section className="card card--inside" aria-labelledby="inside-title">
            <div className="card__head">
                <h2 id="inside-title" className="card-title">Inside</h2>
                {rooms.length > 1 && <span className="muted" style={{ fontSize: 13 }}>{rooms.length} rooms</span>}
            </div>
            {rooms.map(({ source, reading }) => (
                <div key={source.id} className="room">
                    <div style={{ fontWeight: 500 }}>{rooms.length > 1 ? source.name : 'Now'}</div>
                    <div className="room__temp">{fmt(reading.temp)}°</div>
                    <div className="room__meta">
                        {[
                            reading.feels != null && `Feels ${fmt(reading.feels)}°`,
                            reading.humidity != null && `${fmt(reading.humidity, 0)}%`,
                            reading.min != null && reading.max != null && `${fmt(reading.min)}–${fmt(reading.max)}° today`,
                            staleness(reading.time, today.time),
                        ].filter(Boolean).join(' · ')}
                    </div>
                </div>
            ))}
        </section>
    );
};

const Compass: React.FC<{ direction?: number }> = ({ direction }) => (
    <svg width={104} height={104} viewBox="0 0 100 100" role="img" aria-label={direction == null ? 'Wind direction unknown' : `Wind from the ${windNameLong(direction)}`}>
        <circle cx={50} cy={50} r={44} style={{ fill: 'var(--compass-face)', stroke: 'var(--wind-ring)' }} strokeWidth={2} />
        {[['N', 50, 17], ['E', 86, 54], ['S', 50, 91], ['W', 14, 54]].map(([label, x, y]) => (
            <text key={label} x={x} y={y} fontSize={11} textAnchor="middle" style={{ fill: 'var(--muted)' }}>{label}</text>
        ))}
        {direction != null && (
            <g transform={`rotate(${(direction + 180) % 360} 50 50)`}>
                <path d="M50 20 L58 54 L50 47 L42 54 Z" style={{ fill: 'var(--wind-fg)' }} />
            </g>
        )}
    </svg>
);

/** The rose's eight sectors, 0 (north) to 7, clockwise. */
const SECTORS = [0, 1, 2, 3, 4, 5, 6, 7];

const WindRose: React.FC<{ records: HourRecord[]; current?: number }> = ({ records, current }) => {
    const sectors = new Array(8).fill(0);
    for (const record of records) {
        if (record.winddir != null && (record.windspeedkph ?? 0) > 0) {
            sectors[Math.round((((record.winddir % 360) + 360) % 360) / 45) % 8]++;
        }
    }
    const max = Math.max(1, ...sectors);
    const currentSector = current == null ? -1 : Math.round((((current % 360) + 360) % 360) / 45) % 8;
    const busiest = sectors.indexOf(Math.max(...sectors));
    const point = (r: number, a: number) => `${(50 + r * Math.sin(a)).toFixed(1)} ${(50 - r * Math.cos(a)).toFixed(1)}`;
    return (
        <figure style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
            <svg width={120} height={120} viewBox="0 0 100 100" role="img" aria-label={sectors.some(Boolean) ? `Wind over the last 24 hours, mostly from the ${windNameLong(busiest * 45)}` : 'No wind recorded in the last 24 hours'}>
                <circle cx={50} cy={50} r={42} style={{ fill: 'none', stroke: 'var(--wind-ring)' }} strokeWidth={1} />
                <circle cx={50} cy={50} r={21} style={{ fill: 'none', stroke: 'var(--wind-ring)' }} strokeWidth={1} strokeDasharray="2 3" />
                {SECTORS.map(s => {
                    const count = sectors[s];
                    if (!count) return null;
                    const r = 6 + (36 * count) / max;
                    const a1 = ((s * 45 - 19) * Math.PI) / 180;
                    const a2 = ((s * 45 + 19) * Math.PI) / 180;
                    return (
                        <path
                            key={s}
                            d={`M50 50 L${point(r, a1)} A${r.toFixed(1)} ${r.toFixed(1)} 0 0 1 ${point(r, a2)} Z`}
                            style={{ fill: s === currentSector ? 'var(--wind-fg)' : 'var(--wind-soft)' }}
                        />
                    );
                })}
                <text x={50} y={7} fontSize={8} textAnchor="middle" style={{ fill: 'var(--muted)' }}>N</text>
            </svg>
            <figcaption className="muted" style={{ fontSize: 12, maxWidth: 90 }}>Direction over the last 24 h</figcaption>
        </figure>
    );
};

const WindCard: React.FC<{ today: TodayData; records: HourRecord[] }> = ({ today, records }) => {
    const peakGust = Math.max(today.windgustkph ?? 0, ...records.map(r => r.windgustkph ?? 0));
    return (
        <section className="card card--wind" aria-labelledby="wind-title">
            <div style={{ display: 'flex', alignItems: 'center', gap: 18 }}>
                <Compass direction={today.winddir} />
                <div>
                    <h2 id="wind-title" className="card-title">Wind</h2>
                    <div className="num" style={{ fontSize: 32, color: 'var(--wind-fg)' }}>
                        {fmt(today.windspeedkph, 0)} <span style={{ fontSize: 15 }}>kph {windName(today.winddir)}</span>
                    </div>
                    <div className="muted" style={{ fontSize: 13 }}>
                        {today.winddir != null && <>from the {windNameLong(today.winddir)}<br /></>}
                        gusting to {fmt(today.windgustkph, 0)} kph · 24 h peak {fmt(peakGust, 0)} kph
                    </div>
                </div>
            </div>
            <WindRose records={records} current={today.winddir} />
        </section>
    );
};

const UvCard: React.FC<{ today: TodayData }> = ({ today }) => {
    const level = uvLevel(today.uv);
    const peak = uvLevel(today.maxuv);
    return (
        <section className="card card--uv" aria-labelledby="uv-title">
            <div className="card__head">
                <h2 id="uv-title" className="card-title">UV index</h2>
                <span className="num" style={{ fontSize: 22, color: 'var(--uv-fg)' }}>{fmt(today.uv, 0)} · {level.label}</span>
            </div>
            <div className="scale" aria-hidden="true">
                {['#3A9E4A', '#E8B500', '#E8730C', '#D7301F', '#8E44AD'].map(c => <span key={c} style={{ background: c }} />)}
                <div className="scale__marker" style={{ left: `${uvScalePosition(today.uv) * 100}%` }} />
            </div>
            <div className="muted" style={{ fontSize: 13 }}>Peak today {fmt(today.maxuv, 0)} ({peak.label.toLowerCase()})</div>
        </section>
    );
};

const SunCard: React.FC<{ today: TodayData }> = ({ today }) => {
    if (!today.sunrise || !today.sunset) {
        return (
            <section className="card card--sun" aria-labelledby="sun-title">
                <h2 id="sun-title" className="card-title">Sun</h2>
                <p className="muted" style={{ fontSize: 13, marginTop: 8 }}>No sunrise or sunset today.</p>
            </section>
        );
    }
    const rise = Temporal.Instant.from(today.sunrise);
    const set = Temporal.Instant.from(today.sunset);
    const now = Temporal.Now.instant();
    const dayStart = rise.toZonedDateTimeISO(zone).startOfDay().toInstant();
    const minutesOfDay = (i: Temporal.Instant) => i.since(dayStart).total('minutes');
    const frac = (i: Temporal.Instant) => Math.min(1, Math.max(0, minutesOfDay(i) / 1440));
    const left = set.since(now).total('minutes');
    const length = set.since(rise).total('minutes');
    const status = Temporal.Instant.compare(now, rise) < 0
        ? `Rises in ${duration(rise.since(now).total('minutes'))}`
        : left > 0 ? `${duration(left)} of daylight left` : 'The sun has set';
    return (
        <section className="card card--sun" aria-labelledby="sun-title">
            <div className="card__head">
                <h2 id="sun-title" className="card-title">Sun</h2>
                <span className="num" style={{ fontSize: 16, color: 'var(--sun-fg)' }}>{status}</span>
            </div>
            <div className="daylight" aria-hidden="true">
                <div className="daylight__day" style={{ left: `${frac(rise) * 100}%`, width: `${(frac(set) - frac(rise)) * 100}%` }} />
                <div className="daylight__past" style={{ left: `${frac(rise) * 100}%`, width: `${Math.max(0, Math.min(frac(now), frac(set)) - frac(rise)) * 100}%` }} />
                <div className="daylight__sun" style={{ left: `${frac(now) * 100}%` }} />
            </div>
            <div className="spread"><span>Sunrise {clock(today.sunrise)}</span><span>Day length {duration(length)}</span><span>Sunset {clock(today.sunset)}</span></div>
        </section>
    );
};

const ConditionCards: React.FC<{ today: TodayData; records: HourRecord[] }> = ({ today, records }) => (
    <div className="cards">
        <InsideCard today={today} />
        <WindCard today={today} records={records} />
        <UvCard today={today} />
        <SunCard today={today} />
    </div>
);

export default ConditionCards;
