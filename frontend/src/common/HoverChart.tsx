import React, { useCallback, useMemo, useState } from 'react';
import type { Series } from '../api/series.tsx';

export interface ChartLine {
    name: string;
    color: string;
    unit: string;
    values: Series;
    places?: number;
    dash?: string;
    width?: number;
    area?: boolean;
    /** Plot against a second scale, labelled on the left, for a unit the
     * other lines don't share. */
    ownScale?: boolean;
}

export interface ChartBars {
    name: string;
    color: string;
    unit: string;
    values: Series;
    places?: number;
}

export interface ChartTick {
    label: string;
    index: number;
}

interface Props {
    lines: ChartLine[];
    bars?: ChartBars;
    /** One label per slot; used in the hover tooltip. */
    labels: string[];
    ticks?: ChartTick[];
    nights?: [number, number][];
    /** Fraction across the chart for the "now" marker, if any. */
    nowFrac?: number | null;
    height: number;
    zeroBase?: boolean;
    ariaLabel: string;
    /** Lines carry on across this many missing slots or fewer, as for a
     * brief outage; longer gaps break them. None unless given. */
    bridge?: number;
    /** Plot each value at the middle of its slot, not on a slot boundary,
     * so bars at either end aren't cut in half (as for months of a year). */
    slotted?: boolean;
    /** Share of the height kept below the lines for the bars. */
    barShare?: number;
}

const W = 1000;

const fmtValue = (value: number, places: number) => value.toFixed(places);

/** Splits a series at gaps longer than `bridge` slots, so lines only join
 * readings either side of a short one. */
const segments = (values: Series, bridge: number): { index: number; value: number }[][] => {
    const result: { index: number; value: number }[][] = [];
    let current: { index: number; value: number }[] = [];
    values.forEach((value, index) => {
        if (value == null) {
            return;
        }
        const previous = current[current.length - 1];
        if (previous && index - previous.index - 1 > bridge) {
            result.push(current);
            current = [];
        }
        current.push({ index, value });
    });
    if (current.length) result.push(current);
    return result;
};

const HoverChart: React.FC<Props> = ({ lines, bars, labels, ticks, nights = [], nowFrac = null, height, zeroBase, ariaLabel, bridge = 0, slotted = false, barShare = 0.3 }) => {
    const [hover, setHover] = useState<number | null>(null);
    const slots = labels.length;
    const last = Math.max(1, slots - 1);
    const X = useCallback((i: number) => (slotted ? (i + 0.5) / Math.max(1, slots) : i / last) * W, [slotted, slots, last]);

    const geometry = useMemo(() => {
        const top = 10;
        const bottom = bars ? height * barShare : 8;
        const scaleFor = (group: ChartLine[]) => {
            const all = group.flatMap(line => line.values.filter((v): v is number => v != null));
            let lo = all.length ? Math.min(...all) : 0;
            let hi = all.length ? Math.max(...all) : 1;
            if (zeroBase) lo = Math.min(0, lo);
            if (hi === lo) hi = lo + 1;
            const pad = (hi - lo) * 0.12;
            if (!zeroBase) lo -= pad;
            hi += pad;
            return { lo, hi, Y: (v: number) => height - bottom - ((v - lo) / (hi - lo)) * (height - bottom - top) };
        };
        const own = lines.filter(line => line.ownScale);
        const shared = scaleFor(lines.filter(line => !line.ownScale));
        const second = own.length ? scaleFor(own) : null;
        const yOf = (line: ChartLine) => (line.ownScale && second ? second : shared).Y;

        const paths = lines.map(line => {
            const Y = yOf(line);
            return segments(line.values, bridge).map(seg => ({
                start: seg[0].index,
                line: seg.map(p => `${X(p.index).toFixed(1)},${Y(p.value).toFixed(1)}`).join(' '),
                area: `${X(seg[0].index).toFixed(1)},${height} ${seg.map(p => `${X(p.index).toFixed(1)},${Y(p.value).toFixed(1)}`).join(' ')} ${X(seg[seg.length - 1].index).toFixed(1)},${height}`,
            }));
        });

        let barRects: { x: number; y: number; w: number; h: number }[] = [];
        if (bars) {
            const barMax = Math.max(0.5, ...bars.values.filter((v): v is number => v != null));
            const barWidth = Math.max(1, (W / (slotted ? slots : last)) * 0.6);
            barRects = bars.values.flatMap((v, i) => {
                if (v == null || v <= 0) return [];
                const h = (v / barMax) * height * (barShare - 0.04);
                return [{ x: X(i) - barWidth / 2, y: height - h, w: barWidth, h }];
            });
        }
        // With two scales, each label names its unit so they can't be confused.
        const labelsFor = ({ lo, hi }: { lo: number; hi: number }, unit: string, left: boolean) => {
            const span = hi - lo;
            const places = span > 30 ? 0 : 1;
            const suffix = second ? unit : unit.trim() === '°' ? '°' : '';
            return [0.25, 0.75].map(f => ({
                top: ((top + (height - bottom - top) * f) / height) * 100,
                text: fmtValue(hi - span * f, places) + suffix,
                left,
            }));
        };
        const yLabels = [
            ...labelsFor(shared, lines.find(line => !line.ownScale)?.unit ?? '', false),
            ...(second ? labelsFor(second, own[0].unit, true) : []),
        ];
        return { yOf, paths, barRects, yLabels, grid: [0.25, 0.5, 0.75].map(f => top + (height - bottom - top) * f) };
    }, [lines, bars, height, zeroBase, X, last, bridge, slots, slotted, barShare]);

    const lastIndexWithData = useMemo(() => {
        let max = -1;
        for (const series of [...lines.map(l => l.values), ...(bars ? [bars.values] : [])]) {
            series.forEach((v, i) => { if (v != null && i > max) max = i; });
        }
        return max;
    }, [lines, bars]);

    const setFromPointer = (event: React.PointerEvent<HTMLDivElement>) => {
        const rect = event.currentTarget.getBoundingClientRect();
        const frac = (event.clientX - rect.left) / rect.width;
        const index = slotted ? Math.floor(frac * slots) : Math.round(frac * last);
        setHover(Math.max(0, Math.min(Math.max(0, lastIndexWithData), index)));
    };

    const onKeyDown = (event: React.KeyboardEvent<HTMLDivElement>) => {
        const current = hover ?? lastIndexWithData;
        const step = event.shiftKey ? 6 : 1;
        if (event.key === 'ArrowLeft') {
            setHover(Math.max(0, current - step));
            event.preventDefault();
        } else if (event.key === 'ArrowRight') {
            setHover(Math.min(lastIndexWithData, current + step));
            event.preventDefault();
        } else if (event.key === 'Escape') {
            setHover(null);
        }
    };

    const hoverX = hover != null ? X(hover) / 10 : 0;
    const tipOnLeft = hoverX > 62;
    const rows = hover == null ? [] : [
        ...lines.filter(l => l.values[hover] != null).map(l => ({
            key: l.name, name: l.name, color: l.color, swatch: 'line' as const,
            value: fmtValue(l.values[hover] as number, l.places ?? 1) + l.unit,
        })),
        ...(bars && bars.values[hover] != null ? [{
            key: bars.name, name: bars.name, color: bars.color, swatch: 'bar' as const,
            value: fmtValue(bars.values[hover] as number, bars.places ?? 1) + bars.unit,
        }] : []),
    ];

    return (
        <div className="chart">
            <div className="chart__plot" style={{ height }}>
                <svg className="chart__svg" viewBox={`0 0 ${W} ${height}`} preserveAspectRatio="none" aria-hidden="true">
                    {nights.map(([from, to]) => (
                        <rect key={`${from}-${to}`} x={from * W} y={0} width={Math.max(0, (to - from) * W)} height={height} style={{ fill: 'var(--night)' }} />
                    ))}
                    {geometry.grid.map(y => (
                        <line key={y} x1={0} x2={W} y1={y} y2={y} style={{ stroke: 'var(--grid)' }} strokeWidth={1} vectorEffect="non-scaling-stroke" />
                    ))}
                    {bars && geometry.barRects.map(r => (
                        <rect key={r.x} x={r.x} y={r.y} width={r.w} height={r.h} style={{ fill: bars.color }} />
                    ))}
                    {lines.map((line, li) => line.area && geometry.paths[li].map(seg => (
                        <polygon key={`a-${line.name}-${seg.start}`} points={seg.area} style={{ fill: line.color }} opacity={0.12} />
                    )))}
                    {lines.map((line, li) => geometry.paths[li].map(seg => (
                        <polyline
                            key={`l-${line.name}-${seg.start}`}
                            points={seg.line}
                            fill="none"
                            style={{ stroke: line.color }}
                            strokeWidth={line.width ?? 2}
                            strokeDasharray={line.dash}
                            strokeLinejoin="round"
                            vectorEffect="non-scaling-stroke"
                        />
                    )))}
                </svg>
                {geometry.yLabels.map(label => (
                    <div key={`${label.left}-${label.top}`} className={label.left ? 'chart__ylabel chart__ylabel--left' : 'chart__ylabel'} style={{ top: `${label.top}%` }}>{label.text}</div>
                ))}
                {nowFrac != null && nowFrac >= 0 && nowFrac < 1 && <div className="chart__now" style={{ left: `${nowFrac * 100}%` }} />}
                {hover != null && (
                    <>
                        <div className="chart__cross" style={{ left: `${hoverX}%` }} />
                        {lines.filter(l => l.values[hover] != null).map(l => (
                            <div
                                key={l.name}
                                className="chart__dot"
                                style={{
                                    left: `${hoverX}%`,
                                    top: `${(geometry.yOf(l)(l.values[hover] as number) / height) * 100}%`,
                                    background: l.color,
                                    boxShadow: `0 0 0 1px ${l.color}`,
                                }}
                            />
                        ))}
                        <div
                            className="chart__tip"
                            style={tipOnLeft
                                ? { right: `${100 - hoverX}%`, marginRight: 12 }
                                : { left: `${hoverX}%`, marginLeft: 12 }}
                        >
                            <div className="chart__tip-title">{labels[hover]}</div>
                            {rows.length === 0 && <div className="muted">No data</div>}
                            {rows.map(row => (
                                <div key={row.key} className="chart__tip-row">
                                    <span>
                                        <span style={row.swatch === 'line'
                                            ? { width: 10, height: 3, borderRadius: 2, background: row.color }
                                            : { width: 8, height: 8, background: row.color }} />
                                        {row.name}
                                    </span>
                                    <b>{row.value}</b>
                                </div>
                            ))}
                        </div>
                    </>
                )}
                <div
                    className="chart__capture"
                    role="group"
                    tabIndex={0}
                    aria-label={`${ariaLabel}. Hover, touch, or use the arrow keys to read values.`}
                    onPointerMove={setFromPointer}
                    onPointerDown={setFromPointer}
                    onPointerLeave={() => setHover(null)}
                    onBlur={() => setHover(null)}
                    onKeyDown={onKeyDown}
                />
                <div className="visually-hidden" aria-live="polite">
                    {hover != null ? `${labels[hover]}: ${rows.map(r => `${r.name} ${r.value}`).join(', ')}` : ''}
                </div>
            </div>
            {ticks && ticks.length > 0 && (
                <div className="chart__ticks" aria-hidden="true">
                    {ticks.map(tick => (
                        <span
                            key={`${tick.index}-${tick.label}`}
                            style={{
                                left: `${(X(tick.index) / W) * 100}%`,
                                transform: slotted ? 'translateX(-50%)' : tick.index === 0 ? 'none' : tick.index >= last ? 'translateX(-100%)' : 'translateX(-50%)',
                            }}
                        >
                            {tick.label}
                        </span>
                    ))}
                </div>
            )}
        </div>
    );
};

export default HoverChart;
