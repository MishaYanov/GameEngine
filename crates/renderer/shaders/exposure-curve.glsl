const float HDR_LIMIT = 65504.0;
const float METER_BLACK_FLOOR = 1e-6;
const float METER_MIDDLE_GREY = 0.18;
const vec3 EXPOSURE_LUMA = vec3(0.2126, 0.7152, 0.0722);

vec3 finiteRadiance(vec3 radiance) {
    return clamp(mix(radiance, vec3(0.0), isnan(radiance)), 0.0, HDR_LIMIT);
}

vec3 mapExposure(vec3 radiance, float ev) {
    vec3 exposed = finiteRadiance(radiance) * exp2(clamp(ev, -8.0, 8.0));
    float luminance = dot(exposed, EXPOSURE_LUMA);
    float divisor = 1.0 + luminance;
    vec3 mapped = exposed / divisor;
    float peak = max(mapped.x, max(mapped.y, mapped.z));
    if (peak > 1.0) {
        // Reduce chroma toward a neutral color of the same luminance. This
        // fits saturated HDR values without clipping individual channels.
        float neutral = luminance / divisor;
        mapped = mix(vec3(neutral), mapped, (1.0 - neutral) / (peak - neutral));
    }
    return clamp(mapped, 0.0, 1.0);
}

vec3 linearToSrgb(vec3 linear) {
    return mix(1.055 * pow(linear, vec3(1.0 / 2.4)) - 0.055, linear * 12.92,
        lessThanEqual(linear, vec3(0.0031308)));
}
