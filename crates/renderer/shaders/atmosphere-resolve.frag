#version 450
#extension GL_GOOGLE_include_directive : require
#include "atmosphere-medium.glsl"
#include "atmosphere-view.glsl"

layout(set = 0, binding = 1) uniform sampler2D opaqueDepth;
layout(set = 0, binding = 3) uniform sampler2D halfScatter;
layout(set = 0, binding = 4) uniform sampler2D halfEndDistance;
layout(location = 0) out vec4 scatteredAndTransmission;

void main() {
    scatteredAndTransmission = vec4(0.0, 0.0, 0.0, 1.0);
    ivec2 pixel = ivec2(gl_FragCoord.xy);
    if (any(lessThan(pixel, ivec2(0))) || any(greaterThanEqual(pixel, textureSize(opaqueDepth, 0)))) return;
    ivec2 halfExtent = min(textureSize(halfScatter, 0), textureSize(halfEndDistance, 0));
    ivec2 last = min((view.contentRect.zw + 1) / 2, halfExtent) - 1;
    if (any(lessThanEqual(view.contentRect.zw, ivec2(0))) || any(lessThan(last, ivec2(0)))) return;
    vec2 local = gl_FragCoord.xy - vec2(view.contentRect.xy);
    if (any(lessThan(local, vec2(0.0))) || any(greaterThanEqual(local, vec2(view.contentRect.zw)))) return;
    vec2 ndc = (local / vec2(view.contentRect.zw)) * 2.0 - 1.0;
    AtmosphereMedium medium = viewAtmosphereMedium();
    AtmosphereRay ray;
    float depth = texelFetch(opaqueDepth, pixel, 0).r;
    if (!reconstructAtmosphereRay(view.inverseViewProjection, view.qualityAndProjection.y != 0u,
        ndc, depth, medium.endDistance, ray)) return;
    float tau = atmosphereOpticalDepth(medium, ray, medium.startDistance, ray.endDistance);
    float opacity = atmosphereOpacity(tau);
    float transmission = exp(-tau);
    if (opacity <= 0.0) return;

    // Resolve the radiance with distance-aware weights. Transmission is
    // recalculated to the actual full-resolution endpoint, even at a silhouette.
    vec2 grid = (local - 1.5) * 0.5;
    ivec2 low = ivec2(floor(grid));
    vec2 fraction = fract(grid);
    float weightSum = 0.0;
    vec3 radiance = vec3(0.0);
    for (int y = 0; y < 2; ++y) {
        for (int x = 0; x < 2; ++x) {
            ivec2 samplePixel = clamp(low + ivec2(x, y), ivec2(0), last);
            float endDistance = texelFetch(halfEndDistance, samplePixel, 0).r;
            vec4 sampleValue = texelFetch(halfScatter, samplePixel, 0);
            float spatial = mix(1.0 - fraction.x, fraction.x, float(x))
                * mix(1.0 - fraction.y, fraction.y, float(y));
            float weight = spatial * atmosphereDepthWeight(ray.endDistance, endDistance);
            weightSum += weight;
            // A farther depth sample cannot introduce fog beyond this pixel's occluder.
            float silhouette = opacity < sampleValue.a ? opacity / sampleValue.a : 1.0;
            radiance += weight * sampleValue.rgb * silhouette;
        }
    }
    // Blend RGB with ONE and SRC_ALPHA. The target's existing alpha is unchanged.
    scatteredAndTransmission = vec4(atmosphereRadiance(radiance / max(weightSum, 1e-8)), transmission);
}
