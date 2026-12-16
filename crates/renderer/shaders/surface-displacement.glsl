// The same post-skin, post-model offset drives world, marker and shadow projections.
// The two returned components are the derivatives with respect to world X and Z.
vec2 displaceSurface(inout vec4 world, float amplitude) {
    if (amplitude <= 0.0) return vec2(0.0);
    float sx = sin(world.x);
    float cz = cos(world.z);
    world.y += amplitude * sx * cz;
#if defined(DIRECTIONAL_SHADOW) || defined(EDITOR_VERTEX_MARKERS)
    return vec2(0.0);
#else
    return amplitude * vec2(cos(world.x) * cz, -sx * sin(world.z));
#endif
}

// Tangents follow the shear Jacobian and normals its inverse transpose.
// The determinant is one, so the sign of the original tangent stays valid.
void displaceFrame(vec2 slope, inout vec3 normal, inout vec4 tangent) {
    normal.xz -= normal.y * slope;
    tangent.y += dot(slope, tangent.xz);
}
