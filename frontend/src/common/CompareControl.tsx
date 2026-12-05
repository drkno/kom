import { Temporal } from 'temporal-polyfill';

export interface CompareOption<T extends string> {
    value: T;
    label: string;
}

interface Props<T extends string> {
    options: readonly CompareOption<T>[];
    value: T;
    onChange: (value: T) => void;
    /** The option that shows the date picker. */
    dateOption: T;
    picked: Temporal.PlainDate;
    onPick: (date: Temporal.PlainDate) => void;
    maxDate: Temporal.PlainDate;
}

/** "Compare with" dropdown; picking anything but None overlays every chart. */
const CompareControl = <T extends string>({ options, value, onChange, dateOption, picked, onPick, maxDate }: Props<T>) => (
    <>
        <label className="field field--inline">
            Compare with
            <select className="input" value={value} onChange={e => onChange(e.target.value as T)} style={{ fontSize: 13, minHeight: 36 }}>
                {options.map(o => <option key={o.value} value={o.value}>{o.label}</option>)}
            </select>
        </label>
        {value === dateOption && (
            <label className="field field--inline">
                <span className="visually-hidden">Comparison date</span>
                <input
                    type="date"
                    className="input"
                    value={picked.toString()}
                    max={maxDate.toString()}
                    onChange={e => {
                        try {
                            const date = Temporal.PlainDate.from(e.target.value);
                            if (Temporal.PlainDate.compare(date, maxDate) <= 0) onPick(date);
                        } catch {
                            // Ignore partial input while the date is being typed.
                        }
                    }}
                    style={{ fontSize: 13, minHeight: 36 }}
                />
            </label>
        )}
    </>
);

export default CompareControl;
