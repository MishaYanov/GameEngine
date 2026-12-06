#version 450

layout(location = 0) in vec3 inPosition;
layout(location = 1) in vec2 inFlowUv;
layout(location = 2) in vec3 inNormal;
layout(location = 9) in vec2 inFlowSpeed;

layout(location = 0) out vec2 outUv;
layout(location = 1) out vec3 outNormal;
layout(location = 2) out vec3 outWorldPosition;
layout(location = 3) out vec4 outTint;
layout(location = 5) out vec2 outFlowSpeed;

layout(set = 0, binding = 0) uniform CameraUniform {
    mat4 viewProjection;
} camera;

layout(push_constant, std430) uniform ModelPushConstants {
    mat4 model;
    vec4 baseColorFactor;
} modelData;

void main() {
    vec4 world = modelData.model * vec4(inPosition, 1.0);
    gl_Position = camera.viewProjection * world;
    outWorldPosition = world.xyz;
    outUv = inFlowUv;
    outFlowSpeed = inFlowSpeed;
    outTint = modelData.baseColorFactor;
    mat3 linear = mat3(modelData.model);
    float det = determinant(linear);
    outNormal = abs(det) > 1e-12 ? transpose(inverse(linear)) * inNormal : inNormal;
}
