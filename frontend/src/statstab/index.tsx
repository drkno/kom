import React, { useState } from 'react';
import { Temporal } from 'temporal-polyfill';
import { loadMonthlyDataForRange, type MonthRecord } from '../api';
import HoverChart from '../common/HoverChart.tsx';
import Loading from '../common/Loading.tsx';
import { fmt, monthName, uvLevel, zone } from '../util/weather.tsx';

// The station's first full year of data.
const FIRST_YEAR = 2024;
// At most 11 calendar years; must match MAX_MONTHLY_RANGE in backend/src/main.rs.
const MAX_YEARS = 11;

type Agg = (values: number[]) => number;
const max: Agg = v => Math.max(...v);
const min: Agg = v => Math.min(...v);
const sum: Agg = v => v.reduce((a, b) => a + b, 0);
const mean: Agg = v => sum(v) / v.length;

const tint = (hue: number, alpha: number) => `hsla(${hue}, 85%, 55%, ${alpha.toFixed(2)})`;
const tempCell = (t: number) => ({ background: tint(Math.round(220 - Math.max(0, Math.min(1, (t - 4) / 32)) * 200), 0.28) });
const rainCell = (mm: number) => ({ background: tint(214, Math.min(1, mm / 200) * 0.5) });
const daysCell = (d: number) => ({ background: tint(214, Math.min(1, d / 20) * 0.5) });
const humidityCell = (h: number) => ({ background: `hsla(186, 70%, 45%, ${(Math.max(0, (h - 40) / 55) * 0.45).toFixed(2)})` });
const uvCell = (u: number) => { const l = uvLevel(u); return { background: l.colour, color: l.text }; };

interface RowDef {
    group?: string;
    label: string;
    value: (m: MonthRecord) => number | undefined;
    year: Agg;
    places: number;
    style?: (v: number) => React.CSSProperties;
    /** When the month's value happened, for a record. */
    day?: (m: MonthRecord) => string | undefined;
}

const ROWS: RowDef[] = [
    { group: 'Temperature °C', label: 'Record high', value: m => m.tempc_absolute_max, year: max, places: 1, style: tempCell, day: m => m.tempc_absolute_max_day },
    { label: 'Mean maximum', value: m => m.tempc_mean_max, year: mean, places: 1, style: tempCell },
    { label: 'Daily mean', value: m => m.tempc, year: mean, places: 1, style: tempCell },
    { label: 'Mean minimum', value: m => m.tempc_mean_min, year: mean, places: 1, style: tempCell },
    { label: 'Record low', value: m => m.tempc_absolute_min, year: min, places: 1, style: tempCell, day: m => m.tempc_absolute_min_day },
    { group: 'Rain', label: 'Total rainfall mm', value: m => m.totalrainmm, year: sum, places: 1, style: rainCell },
    { label: 'Rainy days', value: m => m.raindayscount, year: sum, places: 0, style: daysCell },
    { group: 'Humidity %', label: 'Average daily max', value: m => m.humidity_mean_max, year: mean, places: 0, style: humidityCell },
    { label: 'Average daily min', value: m => m.humidity_mean_min, year: mean, places: 0, style: humidityCell },
    { group: 'UV index', label: 'Max UV index', value: m => m.uv_absolute, year: max, places: 0, style: uvCell },
    { label: 'Average max UV index', value: m => m.uv_mean, year: mean, places: 1 },
];

// Each month is stamped with the instant it began in the location's zone.
/** Months of the year, 1 to 12. */
const MONTHS = Array.from({ length: 12 }, (_, i) => i + 1);

const monthOf = (m: MonthRecord) => Temporal.Instant.from(m.time).toZonedDateTimeISO(zone).month;
const yearOf = (m: MonthRecord) => Temporal.Instant.from(m.time).toZonedDateTimeISO(zone).year;
/** "12 Jan" for a day stamped with the instant it began. */
const dayName = (instant?: string) => {
    if (!instant) return undefined;
    const day = Temporal.Instant.from(instant).toZonedDateTimeISO(zone);
    return `${day.day} ${monthName(day.month)}`;
};
/** The month whose `pick` is most extreme by `better`, ties to the earliest. */
const extremeMonth = (months: MonthRecord[], pick: (m: MonthRecord) => number | undefined, better: (a: number, b: number) => boolean) =>
    months.reduce<MonthRecord | undefined>((best, m) => {
        const v = pick(m);
        return v != null && (best == null || better(v, pick(best)!)) ? m : best;
    }, undefined);

const YearCard: React.FC<{ year: number; months: MonthRecord[]; currentYear: number }> = ({ year, months, currentYear }) => {
    const byMonth: (MonthRecord | undefined)[] = Array.from({ length: 12 }, (_, i) => months.find(m => monthOf(m) === i + 1));
    const present = byMonth.filter((m): m is MonthRecord => !!m);
    const values = (pick: (m: MonthRecord) => number | undefined) => present.map(pick).filter((v): v is number => v != null);
    const series = (pick: (m: MonthRecord) => number | undefined) => byMonth.map(m => (m ? pick(m) ?? null : null));

    if (present.length === 0) {
        return (
            <section className="year-card" aria-labelledby={`year-${year}`}>
                <div className="year-card__head">
                    <h2 id={`year-${year}`} className="page-title">{year}</h2>
                    <p className="muted">No data is available for {year}.</p>
                </div>
            </section>
        );
    }

    const lastMonth = Math.max(...present.map(monthOf));
    const note = year === currentYear ? `To ${monthName(lastMonth)} (month so far)` : present.length < 12 ? `${present.length} months of data` : 'Full year';
    const hottest = extremeMonth(present, m => m.tempc_absolute_max, (a, b) => a > b);
    const coldest = extremeMonth(present, m => m.tempc_absolute_min, (a, b) => a < b);
    const wettest = extremeMonth(present, m => m.rain_max_day_mm || undefined, (a, b) => a > b);
    const facts: { label: string; value: string; when?: string }[] = [
        { label: 'Hottest', value: `${fmt(max(values(m => m.tempc_absolute_max)))}°`, when: dayName(hottest?.tempc_absolute_max_day) },
        { label: 'Coldest', value: `${fmt(min(values(m => m.tempc_absolute_min)))}°`, when: dayName(coldest?.tempc_absolute_min_day) },
        {
            label: 'Rainfall',
            value: `${fmt(sum(values(m => m.totalrainmm)), 0)} mm`,
            when: wettest?.rain_max_day && `Wettest ${dayName(wettest.rain_max_day)}, ${fmt(wettest.rain_max_day_mm, 0)} mm`,
        },
        { label: 'Rainy days', value: fmt(sum(values(m => m.raindayscount)), 0) },
    ];

    return (
        <section className="year-card" aria-labelledby={`year-${year}`}>
            <div className="year-card__head">
                <div>
                    <h2 id={`year-${year}`} className="page-title" style={{ fontSize: 32 }}>{year}</h2>
                    <div className="muted" style={{ fontSize: 13 }}>{note}</div>
                </div>
                <dl className="year-card__facts">
                    {facts.map(f => (
                        <div key={f.label}>
                            <dt>{f.label}</dt>
                            <dd className="num">{f.value}</dd>
                            {f.when && <dd className="year-card__when">{f.when}</dd>}
                        </div>
                    ))}
                </dl>
            </div>
            <div className="year-card__chart">
                <div className="legend">
                    <span><i style={{ background: 'var(--c-temp)' }} />Mean max</span>
                    <span><i style={{ background: 'var(--cool)' }} />Mean min</span>
                    <span><i style={{ background: '#7FB2F0', width: 8, height: 8 }} />Rainfall</span>
                </div>
                <HoverChart
                    lines={[
                        { name: 'Mean max', color: 'var(--c-temp)', unit: '°', values: series(m => m.tempc_mean_max), width: 2.5 },
                        { name: 'Mean min', color: 'var(--cool)', unit: '°', values: series(m => m.tempc_mean_min), width: 2.5 },
                    ]}
                    bars={{ name: 'Rainfall', color: '#7FB2F0', unit: ' mm', values: series(m => m.totalrainmm) }}
                    labels={Array.from({ length: 12 }, (_, i) => `${monthName(i + 1)} ${year}`)}
                    ticks={[0, 3, 6, 9, 11].map(i => ({ index: i, label: monthName(i + 1) }))}
                    height={190}
                    barShare={0.36}
                    slotted
                    ariaLabel={`Monthly temperature and rainfall for ${year}`}
                />
            </div>
            <div className="table-scroll">
                <table className="stats-table">
                    <thead>
                        <tr>
                            <th scope="col" className="stats-table__corner">Month</th>
                            {Array.from({ length: 12 }, (_, i) => <th key={i} scope="col">{monthName(i + 1)}</th>)}
                            <th scope="col" className="is-year">Year</th>
                        </tr>
                    </thead>
                    <tbody>
                        {ROWS.map(row => {
                            const yearValues = values(row.value);
                            const yearValue = yearValues.length ? row.year(yearValues) : undefined;
                            return (
                                <tr key={row.label} className={row.group ? 'group-start' : undefined}>
                                    <th scope="row">
                                        {row.group && <div className="stats-table__group">{row.group}</div>}
                                        {row.label}
                                    </th>
                                    {MONTHS.map(month => {
                                        const m = byMonth[month - 1];
                                        const v = m ? row.value(m) : undefined;
                                        const day = m && v != null ? dayName(row.day?.(m)) : undefined;
                                        return <td key={month} style={v != null && row.style ? row.style(v) : undefined} title={day}>{v == null ? <span className="muted">–</span> : fmt(v, row.places)}</td>;
                                    })}
                                    <td className="is-year" style={yearValue != null && row.style ? row.style(yearValue) : undefined}>
                                        {yearValue == null ? '–' : fmt(yearValue, row.places)}
                                    </td>
                                </tr>
                            );
                        })}
                    </tbody>
                </table>
            </div>
        </section>
    );
};

const StatsTab: React.FC = () => {
    const currentYear = Temporal.Now.plainDateISO(zone).year;
    const [range, setRange] = useState({ start: Math.max(FIRST_YEAR, currentYear - 1), end: currentYear });
    const [draft, setDraft] = useState(range);
    const years = Array.from({ length: currentYear - FIRST_YEAR + 1 }, (_, i) => FIRST_YEAR + i);
    const error = draft.start > draft.end
        ? 'The first year must not be after the last'
        : draft.end - draft.start + 1 > MAX_YEARS ? `Pick ${MAX_YEARS} years or fewer` : null;

    const toZoned = (value: string) => Temporal.PlainDateTime.from(value).toZonedDateTime(zone);
    const result = loadMonthlyDataForRange(toZoned(`${range.start}-01-01T00:00:00`), toZoned(`${range.end}-12-31T23:59:59`));

    const byYear = new Map<number, MonthRecord[]>();
    if (!result.loading) {
        for (const month of result.value) {
            const y = yearOf(month);
            byYear.set(y, [...(byYear.get(y) ?? []), month]);
        }
    }
    const shown = years.filter(y => y >= range.start && y <= range.end).reverse();

    return (
        <>
            <section className="page-head">
                <div>
                    <h1 className="page-title">Climate statistics</h1>
                    <p className="page-sub">Monthly records and averages from this station.</p>
                </div>
                <div className="controls">
                    <label className="field">From year
                        <select className="input" value={draft.start} onChange={e => setDraft(d => ({ ...d, start: Number(e.target.value) }))} aria-invalid={!!error} style={{ minWidth: 110 }}>
                            {years.map(y => <option key={y} value={y}>{y}</option>)}
                        </select>
                    </label>
                    <label className="field">To year
                        <select className="input" value={draft.end} onChange={e => setDraft(d => ({ ...d, end: Number(e.target.value) }))} aria-invalid={!!error} style={{ minWidth: 110 }}>
                            {years.map(y => <option key={y} value={y}>{y}</option>)}
                        </select>
                    </label>
                    <button type="button" className="btn" disabled={!!error || (draft.start === range.start && draft.end === range.end)} onClick={() => setRange(draft)}>
                        Show
                    </button>
                </div>
            </section>
            {error && <p className="muted" role="status" style={{ marginTop: -20 }}>{error}</p>}
            {result.loading
                ? <Loading label="Loading statistics" />
                : shown.map(year => <YearCard key={year} year={year} months={byYear.get(year) ?? []} currentYear={currentYear} />)}
        </>
    );
};

export default StatsTab;
