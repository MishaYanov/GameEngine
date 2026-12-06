#ifndef ENGINE_ATMOSPHERE_VIEW
#define ENGINE_ATMOSPHERE_VIEW

layout(set = 0, binding = 0, std140) uniform AtmosphereView {
    mat4 inverseViewProjection;
    mat4 sunViewProjection;
    vec4 tintDensity;
    vec4 falloffBaseStartEnd;
    vec4 scatteringPhase;
    vec4 broadRadiance;
    vec4 sunRadiance;
    vec4 sunDirection;
    ivec4 contentRect;
    uvec4 qualityAndProjection; // steps, perspective, sun shadow enabled, reserved
} view;

AtmosphereMedium viewAtmosphereMedium() {
    return AtmosphereMedium(view.tintDensity.rgb, view.tintDensity.w,
        view.falloffBaseStartEnd.x, view.falloffBaseStartEnd.y, view.falloffBaseStartEnd.z,
        view.falloffBaseStartEnd.w, view.scatteringPhase.x, view.scatteringPhase.y);
}

#endif
