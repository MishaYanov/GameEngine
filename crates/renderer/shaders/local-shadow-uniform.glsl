layout(set = 0, binding = 5, std140) uniform LocalShadowUniform {
    mat4 viewProjection[6];
    vec4 positionRange;
    vec4 info; // One-based light index, layer count, near distance, inverse layer extent.
} localShadow;
