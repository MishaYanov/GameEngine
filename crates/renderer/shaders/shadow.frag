#version 450
#extension GL_GOOGLE_include_directive : require
#include "surface-coverage.glsl"

layout(location = 0) in vec2 inUv;
layout(location = 3) in vec4 inTint;
layout(location = 6) flat in vec4 inSurface;

layout(set = 1, binding = 0) uniform sampler2D textureSampler;
layout(push_constant, std430) uniform ModelPushConstants {
    mat4 model;
    vec4 baseColorFactor;
    uvec4 flags;
} modelData;

void main() {
    if ((modelData.flags.x & 256u) != 0u) {
        float cutoff = (modelData.flags.x & 512u) != 0u ? uintBitsToFloat(modelData.flags.w) : 0.5;
        if (texture(textureSampler, inUv).a * inTint.a < cutoff) discard;
    }
    if (surfaceDissolved(inUv, inSurface.z)) discard;
}
