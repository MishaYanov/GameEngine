// Two shifted samples fade out before their coordinates wrap. This keeps
// varying authored speeds bounded and avoids discontinuities in the clock.
vec3 waterPattern(vec2 flowUv) {
    vec2 phase = vec2(
        flowUv.x * 5.1 + flowUv.y * 3.8,
        flowUv.x * 11.0 - flowUv.y * 2.4
    );
    vec2 resolved = 1.0 - smoothstep(vec2(0.25), vec2(2.5), fwidth(phase));
    float detail = dot(cos(phase) * resolved, vec2(0.58, 0.42));
    vec3 pattern = texture(textureSampler, flowUv * vec2(1.0, 0.7)).rgb;
    return (0.64 + 0.36 * pattern) * (1.0 + 0.16 * detail);
}

vec4 flowingWater() {
    float phase = fract(lighting.wetHorizonTime.w * 0.25);
    float weight = smoothstep(0.0, 0.5, min(phase, 1.0 - phase));
    vec2 travel = vec2(0.0, clamp(inNormalUv.x, 0.0, 30.0) * 4.0);
    vec3 pattern = mix(
        waterPattern(inUv - travel * fract(phase + 0.5)),
        waterPattern(inUv - travel * phase),
        weight
    );

    vec3 normal = dot(inNormal, inNormal) > 1e-8
        ? normalize(inNormal) : vec3(0.0, 1.0, 0.0);
    if (!gl_FrontFacing) normal = -normal;
    vec3 eye = lighting.fogCameraOrigin.xyz - inWorldPosition;
    if (dot(lighting.fogCameraForward.xyz, lighting.fogCameraForward.xyz) > 0.5)
        eye = -lighting.fogCameraForward.xyz;
    eye *= inversesqrt(max(dot(eye, eye), 1e-8));
    float facing = clamp(dot(normal, eye), 0.0, 1.0);
    float fresnel = 0.0204 + 0.9796 * pow(1.0 - facing, 5.0);
    float skyWeight = clamp(reflect(-eye, normal).y, 0.0, 1.0);
    vec3 sky = mix(lighting.wetHorizonTime.rgb, lighting.wetZenithRain.rgb, skyWeight);
    vec3 tint = inTint.rgb * pattern * (0.45 + 0.55 * lighting.ambientCount.rgb);
    return vec4(applyFog(tint + 0.24 * fresnel * sky), clamp(inTint.a, 0.0, 1.0));
}
