import React, { useEffect, useMemo, useRef, useState } from 'react';
import type { Temporal } from 'temporal-polyfill';
import type { HourRecord } from '../api';
import { indoorLabel, useIndoorSources, type IndoorSource } from '../api/indoor.tsx';
import { dewPoint } from '../util';
import { fmt, monthName, toZoned, uvLevel, weekday, windName } from '../util/weather.tsx';
import { WindArrow } from './Icons.tsx';
import Segmented from './Segmented.tsx';

type Group = 'Outdoor' | 'Indoor' | 'Rain' | 'Wind' | 'Humidity & UV';
const FILTERS = ['All', 'Outdoor', 'Indoor', 'Rain', 'Wind', 'Humidity & UV'] as const;
type Filter = typeof FILTERS[number];

interface Row {
    group: Group;
    label: string;
    cell: (record: HourRecord) => React.ReactNode;
}

const num = (value: number | undefined, places = 1) => (value == null ? '--' : fmt(value, places));

const rowsFor = (sources: IndoorSource[]): Row[] => [
    { group: 'Outdoor', label: 'Outside °C', cell: r => num(r.tempc) },
    { group: 'Outdoor', label: 'Feels like °C', cell: r => num(r.feelslike) },
    ...sources.flatMap((source): Row[] => [
        { group: 'Indoor', label: `${indoorLabel(source, sources)} °C`, cell: r => num(source.hourly.temp(r)) },
        ...(source.hourly.feels ? [{ group: 'Indoor' as const, label: `${indoorLabel(source, sources)} feels °C`, cell: (r: HourRecord) => num(source.hourly.feels!(r)) }] : []),
    ]),
    { group: 'Rain', label: 'Rain mm', cell: r => <span style={(r.totalrainmm ?? 0) > 0 ? { color: 'var(--rain-fg)', fontWeight: 600 } : undefined}>{num(r.totalrainmm)}</span> },
    { group: 'Rain', label: 'Peak rate mm/h', cell: r => num(r.peakrainratemm) },
    { group: 'Wind', label: 'Direction', cell: r => <span className="wind-cell"><WindArrow direction={r.winddir} />{windName(r.winddir)}</span> },
    { group: 'Wind', label: 'Wind kph', cell: r => num(r.windspeedkph, 0) },
    { group: 'Wind', label: 'Typical gust kph', cell: r => num(r.windgustmeankph, 0) },
    { group: 'Wind', label: 'Peak gust kph', cell: r => num(r.windgustkph, 0) },
    { group: 'Humidity & UV', label: 'Humidity %', cell: r => num(r.humidity, 0) },
    ...sources.flatMap((source): Row[] => source.hourly.humidity
        ? [{ group: 'Humidity & UV', label: `${indoorLabel(source, sources)} humidity %`, cell: r => num(source.hourly.humidity!(r), 0) }]
        : []),
    { group: 'Humidity & UV', label: 'Dew point °C', cell: r => dewPoint(r.tempc, r.humidity) },
    {
        group: 'Humidity & UV', label: 'UV index', cell: r => {
            if (r.uv == null) return '--';
            const level = uvLevel(r.uv);
            return <span className="uv-chip" style={{ background: level.colour, color: level.text }}>{fmt(r.uv, 0)}</span>;
        },
    },
];

const HourlyTable: React.FC<{ records: HourRecord[]; highlightLast?: boolean; title?: string }> = ({ records, highlightLast = false, title = 'Hourly' }) => {
    const [filter, setFilter] = useState<Filter>('All');
    const scrollRef = useRef<HTMLDivElement>(null);
    const drag = useRef<{ x: number; left: number; moved: boolean } | null>(null);
    const [dragging, setDragging] = useState(false);

    useEffect(() => {
        if (highlightLast && scrollRef.current) {
            scrollRef.current.scrollLeft = scrollRef.current.scrollWidth;
        }
    }, [highlightLast, records.length]);

    const sources = useIndoorSources();
    const allRows = useMemo(() => rowsFor(sources), [sources]);
    const rows = allRows.filter(row => filter === 'All' || row.group === filter);
    // Within a month the day of the month is enough; beyond it, name the
    // month, and the year too once the records span more than one.
    const first = records.length ? toZoned(records[0].time) : undefined;
    const last = records.length ? toZoned(records[records.length - 1].time) : undefined;
    const dayLabel = (time: Temporal.ZonedDateTime) => {
        if (!first || !last || (first.year === last.year && first.month === last.month)) return `${weekday(time)} ${time.day}`;
        return first.year === last.year
            ? `${weekday(time)} ${time.day} ${monthName(time.month)}`
            : `${time.day} ${monthName(time.month)} ${time.year}`;
    };
    const columns = records.map((record, index) => {
        const time = toZoned(record.time);
        const isDayStart = index === 0 || time.hour === 0;
        const isNow = highlightLast && index === records.length - 1;
        return { record, time, isDayStart, isNow };
    });

    const onPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
        if (e.pointerType !== 'mouse' || !scrollRef.current) return;
        drag.current = { x: e.clientX, left: scrollRef.current.scrollLeft, moved: false };
    };
    const onPointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
        if (!drag.current || !scrollRef.current) return;
        const dx = e.clientX - drag.current.x;
        if (Math.abs(dx) > 3 && !drag.current.moved) {
            drag.current.moved = true;
            setDragging(true);
        }
        scrollRef.current.scrollLeft = drag.current.left - dx;
    };
    const endDrag = () => {
        drag.current = null;
        setDragging(false);
    };

    return (
        <div className="table-card">
            <div className="table-card__head">
                <span style={{ fontSize: 14, fontWeight: 600 }}>{title}</span>
                <Segmented label="Filter rows" options={FILTERS} value={filter} onChange={setFilter} />
            </div>
            <div
                ref={scrollRef}
                className={`table-scroll${dragging ? ' is-dragging' : ''}`}
                onPointerDown={onPointerDown}
                onPointerMove={onPointerMove}
                onPointerUp={endDrag}
                onPointerLeave={endDrag}
            >
                {records.length === 0 ? <p className="muted" style={{ padding: 16 }}>No readings in this period.</p> : (
                    <table className="hourly">
                        <thead>
                            <tr>
                                <th className="hourly__label" scope="col"><span className="visually-hidden">Reading</span></th>
                                {columns.map(({ record, time, isDayStart, isNow }) => (
                                    <th
                                        key={record.time}
                                        scope="col"
                                        className={[isDayStart ? 'is-day-start' : '', isNow ? 'is-now' : ''].join(' ')}
                                        style={{ minWidth: 52 }}
                                    >
                                        {isNow ? 'Now' : (
                                            <>
                                                {isDayStart && <div className="day-label">{dayLabel(time)}</div>}
                                                {String(time.hour).padStart(2, '0')}:00
                                            </>
                                        )}
                                    </th>
                                ))}
                            </tr>
                        </thead>
                        <tbody>
                            {rows.map(row => (
                                <tr key={row.label}>
                                    <th scope="row" className="hourly__label">{row.label}</th>
                                    {columns.map(({ record, isDayStart, isNow }) => (
                                        <td key={record.time} className={[isDayStart ? 'is-day-start' : '', isNow ? 'is-now' : ''].join(' ')}>
                                            {row.cell(record)}
                                        </td>
                                    ))}
                                </tr>
                            ))}
                        </tbody>
                    </table>
                )}
            </div>
        </div>
    );
};

export default HourlyTable;
