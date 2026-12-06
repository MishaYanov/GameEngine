// Set zero keeps the scene camera, directional shadow and local shadow
// together. The layer order and bases mirror local_shadow_geometry.rs.
layout(set = 0, binding = 4) uniform sampler2DArray localShadowDepth;
#include "local-shadow-uniform.glsl"

int localShadowFace(vec3 offset) {
    vec3 weight = abs(offset);
    if (weight.x >= weight.y && weight.x >= weight.z) return offset.x >= 0.0 ? 0 : 1;
    if (weight.y >= weight.z) return offset.y >= 0.0 ? 2 : 3;
    return offset.z >= 0.0 ? 4 : 5;
}

const vec3 LOCAL_FACE_FORWARD[6] = vec3[6](
    vec3(1, 0, 0), vec3(-1, 0, 0), vec3(0, 1, 0),
    vec3(0, -1, 0), vec3(0, 0, 1), vec3(0, 0, -1)
);
const vec3 LOCAL_FACE_UP[6] = vec3[6](
    vec3(0, 1, 0), vec3(0, 1, 0), vec3(0, 0, -1),
    vec3(0, 0, 1), vec3(0, 1, 0), vec3(0, 1, 0)
);

float localShadowTap(vec3 position, int layer, vec2 biasTexel, float depthBias) {
    vec4 clip = localShadow.viewProjection[layer] * vec4(position, 1.0);
    if (!(clip.w > 0.0) || any(isnan(clip)) || any(isinf(clip))) return 1.0;
    vec3 ndc = clip.xyz / clip.w;
    if (!(ndc.z > 0.0 && ndc.z < 1.0) || any(isnan(ndc)) || any(isinf(ndc))) return 1.0;
    ivec2 extent = textureSize(localShadowDepth, 0).xy;
    vec2 pixel = floor((0.5 * ndc.xy + 0.5) * vec2(extent) + biasTexel);
    if (any(isnan(pixel)) || any(isinf(pixel))) return 1.0;
    if (localShadow.info.y > 1.0) {
        // A tie on the positive border belongs to the last texel of that face.
        pixel = clamp(pixel, vec2(0.0), vec2(extent - 1));
    } else if (any(lessThan(pixel, vec2(0.0))) || any(greaterThanEqual(pixel, vec2(extent)))) {
        return 1.0;
    }
    ivec2 texel = ivec2(pixel);
    float stored = texelFetch(localShadowDepth, ivec3(texel, layer), 0).r;
    return step(ndc.z - depthBias, stored);
}

float spotConeAttenuation(vec3 direction, vec3 lightToPoint, vec2 outerInnerCosines) {
    float alignment = dot(direction, lightToPoint);
    float span = outerInnerCosines.y - outerInnerCosines.x;
    if (span <= 1e-7) return step(outerInnerCosines.x, alignment);
    float normalized = clamp((alignment - outerInnerCosines.x) / span, 0.0, 1.0);
    return normalized * normalized * (3.0 - 2.0 * normalized);
}

// The selected light only. Compute the small point filter in the receiver
// plane and reselect the cube layer for each tap, including at cube seams.
float localShadowVisibility(int lightIndex, vec3 position, vec3 surfaceNormal, float cosine) {
    if (lightIndex + 1 != int(localShadow.info.x)) return 1.0;
    vec3 origin = localShadow.positionRange.xyz;
    vec3 offset = position - origin;
    float radius = length(offset);
    if (radius <= localShadow.info.z || radius >= localShadow.positionRange.w) return 1.0;
    float depthBias = mix(0.00012, 0.000035, clamp(abs(cosine), 0.0, 1.0));
    if (localShadow.info.y < 2.0) {
        float visible = 0.0;
        for (int y = -1; y <= 1; ++y)
            for (int x = -1; x <= 1; ++x)
                visible += localShadowTap(position, 0, vec2(x, y), depthBias);
        return visible / 9.0;
    }

    int face = localShadowFace(offset);
    vec3 direction = LOCAL_FACE_FORWARD[face];
    vec3 up = LOCAL_FACE_UP[face];
    vec3 right = cross(direction, up);
    float footprint = dot(offset, direction) * 2.0 * localShadow.info.w;
    float receiver = dot(surfaceNormal, offset);
    float visible = 0.0;
    for (int y = -1; y <= 1; ++y) {
        for (int x = -1; x <= 1; ++x) {
            vec3 ray = offset + footprint * (float(x) * right - float(y) * up);
            float denominator = dot(surfaceNormal, ray);
            float radialScale = radius / max(length(ray), 1e-5);
            float scale = abs(denominator) > max(0.001, radius * 0.0005)
                ? clamp(receiver / denominator, radialScale * 0.98, radialScale * 1.02) : radialScale;
            visible += localShadowTap(origin + ray * scale, localShadowFace(ray), vec2(0.0), depthBias);
        }
    }
    return visible / 9.0;
}
