/** Built-in scalar channels shared by material definitions, Timeline cues and machine actions. */
export const MATERIAL_FLOATS = [
    {name: 'saturation', label: 'Saturation', max: 1, neutral: 1},
    {name: 'texture_contribution', label: 'Texture contribution', max: 1, neutral: 1},
    {name: 'normal_strength', label: 'Normal strength', max: 2, neutral: 1},
    {name: 'emission_intensity', label: 'Emission intensity', max: 16, neutral: 1},
    {name: 'dissolve', label: 'Dissolve', max: 1, neutral: 0},
    {name: 'transparency', label: 'Transparency', max: 1, neutral: 0},
    {name: 'displacement', label: 'Displacement', max: 2, neutral: 0},
    {name: 'reflection', label: 'Reflection', max: 1, neutral: 0},
] as const;

export type MaterialFloat = typeof MATERIAL_FLOATS[number]['name'];

export function materialFloat(name: unknown) {
    return MATERIAL_FLOATS.find(channel => channel.name === name);
}

export function validMaterialFloat(name: unknown, value: unknown): boolean {
    const channel = materialFloat(name);
    return !!channel && typeof value === 'number' && value >= 0 && value <= channel.max;
}
