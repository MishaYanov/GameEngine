#version 450
#extension GL_GOOGLE_include_directive : require
#include "exposure-curve.glsl"

layout(location = 0) out vec4 outColor;
layout(set = 0, binding = 0) uniform sampler2D sceneColor;
layout(set = 0, binding = 1, std430) readonly buffer ExposureState { float ev; } state;
layout(push_constant, std430) uniform PresentPush {
    float manualEv;
    uint adaptive;
    uint encodeSrgb;
    uint postEnabled;
    ivec4 contentRect;
    vec4 gradeBloom; // saturation, contrast, bloom intensity and threshold
    vec4 tintVignette;
} present;

vec3 brightRadiance(vec3 color) {
    float y = dot(color, EXPOSURE_LUMA);
    return color * (max(y - present.gradeBloom.w, 0.0) / max(y, 1e-6));
}

// A compact 13-tap kernel over the existing linear world attachment. The
// source may include letterboxing or another viewport outside contentRect.
vec3 bloom(ivec2 pixel, vec3 center) {
    const ivec2 axis[4] = ivec2[](ivec2(1, 0), ivec2(0, 1), ivec2(-1, 0), ivec2(0, -1));
    ivec2 lo = present.contentRect.xy;
    ivec2 hi = lo + present.contentRect.zw - 1;
    vec3 sum = 4.0 * brightRadiance(center);
    for (int i = 0; i < 4; ++i) {
        ivec2 delta = axis[i];
        ivec2 corner = delta + axis[(i + 1) % 4];
        vec3 nearColor = texelFetch(sceneColor, clamp(pixel + delta, lo, hi), 0).rgb;
        vec3 diagonal = texelFetch(sceneColor, clamp(pixel + corner, lo, hi), 0).rgb;
        vec3 farColor = texelFetch(sceneColor, clamp(pixel + 2 * delta, lo, hi), 0).rgb;
        sum += 3.0 * brightRadiance(finiteRadiance(nearColor));
        sum += 2.0 * brightRadiance(finiteRadiance(diagonal));
        sum += brightRadiance(finiteRadiance(farColor));
    }
    return sum * (present.gradeBloom.z / 28.0);
}

vec3 grade(vec3 color, float globalWeight) {
    if (present.gradeBloom.x != 1.0) {
        float y = dot(color, EXPOSURE_LUMA);
        float saturation = mix(1.0, present.gradeBloom.x, clamp(globalWeight, 0.0, 1.0));
        color = mix(vec3(y), color, saturation);
    }
    color = (color - 0.18) * present.gradeBloom.y + 0.18;
    color *= present.tintVignette.rgb;
    vec2 uv = (gl_FragCoord.xy - vec2(present.contentRect.xy)) / vec2(present.contentRect.zw);
    vec2 radius = 2.0 * uv - 1.0;
    float falloff = smoothstep(0.25, 1.0, dot(radius, radius));
    return clamp(color * (1.0 - falloff * present.tintVignette.w), 0.0, 1.0);
}

void main() {
    ivec2 pixel = ivec2(gl_FragCoord.xy);
    vec4 scene = texelFetch(sceneColor, pixel, 0);
    vec3 hdr = scene.rgb;
    if (present.gradeBloom.z > 0.0) {
        hdr = finiteRadiance(hdr);
        hdr += bloom(pixel, hdr);
    }
    float ev = present.adaptive != 0u ? state.ev : present.manualEv;
    vec3 mapped = mapExposure(hdr, ev);
    if (present.postEnabled != 0u) mapped = grade(mapped, scene.a);
    if (present.encodeSrgb != 0u) mapped = linearToSrgb(mapped);
    outColor = vec4(mapped, 1.0);
}
