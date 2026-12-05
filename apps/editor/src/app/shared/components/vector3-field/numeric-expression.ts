import {MAX_AUTHORING_NUMBER_LENGTH} from '../../../core/editor/authoring-number';

// Only arithmetic is allowed. The length bound also caps recursion for nested parentheses.
export function numericExpression(source: string): number | null {
    if (source.length > MAX_AUTHORING_NUMBER_LENGTH) return null;
    const text = source.trim().replace(/^=/, '');
    let index = 0;

    function peek(): string {
        while (/\s/.test(text.charAt(index))) index++;
        return text.charAt(index);
    }
    function atom(): number {
        const token = peek();
        if (token === '+' || token === '-') {
            index++;
            return (token === '-' ? -1 : 1) * atom();
        }
        if (token === '(') {
            index++;
            const result = sum();
            if (peek() !== ')') return NaN;
            index++;
            return result;
        }
        const value = /^(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?/i.exec(text.slice(index))?.[0];
        if (!value) return NaN;
        index += value.length;
        const number = Number(value);
        return Number.isFinite(number) && !(number === 0 && /[1-9]/.test(value.split(/[Ee]/)[0])) ? number : NaN;
    }
    function product(): number {
        let result = atom();
        while (peek() === '*' || peek() === '/') {
            const operator = text.charAt(index++);
            const right = atom();
            result = operator === '*' ? result * right : result / right;
        }
        return result;
    }
    function sum(): number {
        let result = product();
        while (peek() === '+' || peek() === '-') {
            const operator = text.charAt(index++);
            const right = product();
            result = operator === '+' ? result + right : result - right;
        }
        return result;
    }

    const result = sum();
    return peek() === '' && Number.isFinite(result) ? result : null;
}
