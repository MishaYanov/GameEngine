import {parseF32} from '../../../../core/editor/authoring-number';
import type {Vec3} from '../../../../core/editor/editor.models';
import type {ProbeGridLayout} from '../../../../core/editor/probe-grid.models';

export const probeAxes = ['x', 'y', 'z'] as const;
type Coordinates = Record<typeof probeAxes[number], string>;

export interface ProbeGridDraft {
    min: Coordinates;
    max: Coordinates;
    samples: Coordinates;
}

export function probeGridDraft(): ProbeGridDraft {
    return {
        min: {x: '-5', y: '0', z: '-5'},
        max: {x: '5', y: '5', z: '5'},
        samples: {x: '4', y: '4', z: '4'},
    };
}

export function probeGridLayout(draft: ProbeGridDraft): ProbeGridLayout {
    const min = coordinates(draft.min, 'Minimum');
    const max = coordinates(draft.max, 'Maximum');
    const dimensions = coordinates(draft.samples, 'Sample count');
    for (const [index, axis] of probeAxes.entries()) {
        const count = dimensions[index];
        if (!Number.isInteger(count) || count < 2 || count > 16) {
            throw new Error(`${axis.toUpperCase()} needs a whole sample count from 2 to 16.`);
        }
        const start = Math.fround(min[index]);
        const end = Math.fround(max[index]);
        const spacing = Math.fround(Math.fround(end - start) / (count - 1));
        if (!Number.isFinite(spacing) || spacing < 2 ** -126) {
            throw new Error(`Set distinct, increasing ${axis.toUpperCase()} bounds with room between samples.`);
        }
        let previous = start;
        for (let sample = 1; sample < count; sample++) {
            const fraction = sample / (count - 1);
            const next = Math.fround(start * (1 - fraction) + end * fraction);
            if (next <= previous) throw new Error(`${axis.toUpperCase()} bounds must keep every sample position distinct.`);
            previous = next;
        }
    }
    return {min, max, dimensions};
}

function coordinates(value: Coordinates, label: string): Vec3 {
    const read = (axis: keyof Coordinates) => {
        const number = parseF32(value[axis]);
        if (number === null) throw new Error(`${label} ${axis.toUpperCase()} must be a finite number.`);
        return number;
    };
    return [read('x'), read('y'), read('z')];
}
