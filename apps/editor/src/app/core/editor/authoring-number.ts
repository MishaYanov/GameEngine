export const MAX_AUTHORING_NUMBER_LENGTH = 128;

const hundredths = new Intl.NumberFormat('en-US', {
    useGrouping: false, minimumFractionDigits: 2, maximumFractionDigits: 2,
});

/** Format inputs independently of their backing state. Keep tiny nonzero values distinguishable from zero. */
export function formatDecimalInput(value: number): string {
    if (!Number.isFinite(value)) return String(value);
    if ((value !== 0 && Math.abs(value) < 0.005) || Math.abs(value) > Number.MAX_SAFE_INTEGER) {
        return value.toExponential(2);
    }
    return hundredths.format(value === 0 ? 0 : value);
}

/** Only round explicit edits. Keep fine increments that would otherwise collapse to zero. */
export function roundDecimalInput(value: number): number {
    return Math.abs(value) < 0.005 ? value : Number(hundredths.format(value));
}

/** Short display for Inspector controls. A small nonzero value stays visible. */
export function formatInspectorNumber(value: number): string {
    if (!Number.isFinite(value)) return String(value);
    const rounded = Number(value.toFixed(2));
    if ((rounded === 0 && value !== 0) || Math.abs(value) >= 1e8) {
        const [mantissa, exponent] = value.toExponential(2).split('e');
        return Number(mantissa) + 'e' + Number(exponent);
    }
    return String(rounded);
}

/** Parse a complete numeric draft without losing nonzero values to f32 underflow. */
export function parseF32(raw: string): number | null {
    if (raw.length > MAX_AUTHORING_NUMBER_LENGTH) return null;
    const text = raw.trim();
    if (!/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?$/.test(text)) return null;
    const value = Number(text);
    const rounded = Math.fround(value);
    if (!Number.isFinite(value) || !Number.isFinite(rounded)) return null;
    if (value === 0 ? /[1-9]/.test(text.split(/[eE]/)[0]) : rounded === 0) return null;
    return value;
}
