import type {ViewportAction, ViewportOrientation} from '../../../../core/editor/viewport-editor.models';

export type Vector = readonly [number, number, number];
export type Turn = Extract<ViewportAction, {type: 'set_view_angles'}>;
const faces = [['left', 'right'], ['bottom', 'top'], ['back', 'front']] as const;
const sides = [-1, 0, 1] as const;
const cuts = [-1, -.56, .56, 1];
const pole = Math.PI / 2 - .0001;

export function direction(position: Vector, target: Vector): Vector {
    const [x, y, z] = position.map((v, i) => v - target[i]);
    const length = Math.hypot(x, y, z);
    return length ? [x / length, y / length, z / length] : [0, 0, 1];
}

export function angles([x, y, z]: Vector, snap = false): Turn {
    return {type: 'set_view_angles', yaw: Math.atan2(-x, z), pitch: -Math.atan2(y, Math.hypot(x, z)), snap};
}

export function turn(start: Turn, dx: number, dy: number): Turn {
    return {...start, yaw: start.yaw - dx, pitch: Math.max(-pole, Math.min(pole, start.pitch + dy)), snap: false};
}

function target(vector: Vector) {
    const names = vector.flatMap((v, i) => v ? [faces[i][v > 0 ? 1 : 0]] : []);
    const face: ViewportOrientation | undefined = names.length === 1 ? names[0] : undefined;
    return {
        key: vector.join(','), name: names.join(' '), face,
        action: face ? {type: 'orient', orientation: face} as const : angles(vector, true),
    };
}

export const directions = sides.flatMap(x => sides.flatMap(y => sides.flatMap(z =>
    x || y || z ? [target([x, y, z])] : [],
)));

// Orthographic projection onto the native orbit camera's right and up axes.
// Adjacent outer cells on two or three faces share the same edge or corner target.
export function cubeFaces(eye: Vector) {
    const [x, y, z] = eye;
    const h = Math.hypot(x, z);
    const rx = h > 1e-6 ? z / h : 1;
    const rz = h > 1e-6 ? -x / h : 0;
    const project = ([a, b, c]: Vector) => ({
        x: 48 + 27 * (rx * a + rz * c),
        y: 48 - 27 * (y * rz * a + h * b - y * rx * c),
    });
    return eye.flatMap((depth, axis) => {
        if (Math.abs(depth) < .002) return [];
        const side = Math.sign(depth);
        const point = (u: number, v: number): Vector =>
            axis === 0 ? [side, u, v] : axis === 1 ? [v, side, u] : [u, v, side];
        const tiles = sides.flatMap((u, i) => sides.map((v, j) => {
            const points = [
                point(cuts[i], cuts[j]), point(cuts[i + 1], cuts[j]),
                point(cuts[i + 1], cuts[j + 1]), point(cuts[i], cuts[j + 1]),
            ].map(project).map(p => p.x.toFixed(2) + ',' + p.y.toFixed(2)).join(' ');
            return {...target(point(u, v)), points, center: !u && !v};
        }));
        return [{
            axis, tiles, center: project(point(0, 0)), showLabel: Math.abs(depth) > .34,
            label: (side < 0 ? '−' : '') + 'XYZ'[axis],
        }];
    });
}
