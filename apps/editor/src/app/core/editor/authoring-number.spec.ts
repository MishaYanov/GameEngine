import {formatDecimalInput, MAX_AUTHORING_NUMBER_LENGTH, parseF32, roundDecimalInput} from './authoring-number';

describe('decimal inputs', () => {
    it('pads hundredths, rounds decimal ties consistently and suppresses negative zero', () => {
        expect([0, -0, 1, -1.2, 1.005, -1.005].map(formatDecimalInput))
            .toEqual(['0.00', '0.00', '1.00', '-1.20', '1.01', '-1.01']);
        expect([1.005, -1.005, 2.343].map(roundDecimalInput)).toEqual([1.01, -1.01, 2.34]);
    });

    it('keeps fine values visible and large coordinates distinct', () => {
        expect(formatDecimalInput(-0.00002)).toBe('-2.00e-5');
        expect(roundDecimalInput(0.001)).toBe(0.001);
        expect(formatDecimalInput(100000012.34)).toBe('100000012.34');
    });
});

describe('parseF32', () => {
    it('accepts signed, decimal and scientific notation without prematurely rounding', () => {
        expect(parseF32(' -1.25 ')).toBe(-1.25);
        expect(parseF32('+.125')).toBe(0.125);
        expect(parseF32('2.')).toBe(2);
        expect(parseF32('1.2e-3')).toBe(0.0012);
        expect(parseF32('0e-999')).toBe(0);
    });

    it('rejects incomplete numbers, nonzero underflow, overflow and overlong input', () => {
        for (const text of ['-', '2e', '0x12', '1e-999', '1e-46', '3.5e38']) {
            expect(parseF32(text)).toBeNull();
        }
        expect(parseF32('0'.repeat(MAX_AUTHORING_NUMBER_LENGTH - 1) + '1')).toBe(1);
        expect(parseF32('0'.repeat(MAX_AUTHORING_NUMBER_LENGTH) + '1')).toBeNull();
    });
});
