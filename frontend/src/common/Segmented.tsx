const Segmented = <T extends string>({ label, options, value, onChange }: {
    label: string;
    options: readonly T[];
    value: T;
    onChange: (value: T) => void;
}) => (
    <div className="segmented" role="group" aria-label={label}>
        {options.map(option => (
            <button key={option} type="button" aria-pressed={option === value} onClick={() => onChange(option)}>
                {option}
            </button>
        ))}
    </div>
);

export default Segmented;
