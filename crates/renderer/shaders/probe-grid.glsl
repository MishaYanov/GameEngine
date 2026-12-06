layout(set = 0, binding = 6, std430) readonly buffer DiffuseProbeGrid {
    vec4 origin;
    vec4 reciprocalSpacing;
    uvec4 dimensions;
    vec4 irradiance[];
} probes;

vec3 probeSample(uvec3 cell) {
    uint index = (cell.z * probes.dimensions.y + cell.y) * probes.dimensions.x + cell.x;
    return probes.irradiance[index].xyz;
}

vec3 probeIndirect(vec3 position, vec3 ambient) {
    vec3 cell = (position - probes.origin.xyz) * probes.reciprocalSpacing.xyz;
    uvec3 last = probes.dimensions.xyz - 1u;
    // Ordered comparisons also reject non-finite sample coordinates before indexing.
    if (!all(greaterThan(cell, vec3(0.0))) || !all(lessThan(cell, vec3(last)))) return ambient;
    vec3 edge = min(cell, vec3(last) - cell);
    float distanceToFace = min(edge.x, min(edge.y, edge.z));

    uvec3 low = uvec3(floor(cell));
    uvec3 high = min(low + 1u, last);
    vec3 f = fract(cell);
    vec3 nearRow = mix(
        mix(probeSample(low), probeSample(uvec3(high.x, low.yz)), f.x),
        mix(probeSample(uvec3(low.x, high.y, low.z)), probeSample(uvec3(high.xy, low.z)), f.x), f.y);
    vec3 farRow = mix(
        mix(probeSample(uvec3(low.xy, high.z)), probeSample(uvec3(high.x, low.y, high.z)), f.x),
        mix(probeSample(uvec3(low.x, high.yz)), probeSample(high), f.x), f.y);
    return mix(ambient, mix(nearRow, farRow, f.z), smoothstep(0.0, 1.0, distanceToFace));
}
