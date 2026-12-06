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
} present;

void main() {
    vec3 hdr = texelFetch(sceneColor, ivec2(gl_FragCoord.xy), 0).rgb;
    float ev = present.adaptive != 0u ? state.ev : present.manualEv;
    vec3 mapped = mapExposure(hdr, ev);
    if (present.encodeSrgb != 0u) mapped = linearToSrgb(mapped);
    outColor = vec4(mapped, 1.0);
}
