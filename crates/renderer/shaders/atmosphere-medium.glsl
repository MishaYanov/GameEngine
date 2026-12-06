// Height-dependent single scattering in a medium with zero emission.
#ifndef ENGINE_ATMOSPHERE_MEDIUM
#define ENGINE_ATMOSPHERE_MEDIUM

const float ATMOSPHERE_PI = 3.14159265358979323846;
const float ATMOSPHERE_HDR_LIMIT = 65504.0;

struct AtmosphereMedium {
    vec3 tint;
    float density;
    float heightFalloff;
    float baseHeight;
    float startDistance;
    float endDistance;
    float scatteringIntensity;
    float phaseAnisotropy;
};

struct AtmosphereRay {
    vec3 origin;
    vec3 direction;
    float endDistance;
};

bool atmosphereFinite(vec3 value) {
    return !any(isnan(value)) && !any(isinf(value));
}

vec3 atmosphereRadiance(vec3 value) {
    return clamp(mix(value, vec3(0.0), isnan(value)), 0.0, ATMOSPHERE_HDR_LIMIT);
}

vec3 atmosphereDirection(vec3 direction) {
    if (!atmosphereFinite(direction)) return vec3(0.0);
    vec3 magnitude = abs(direction);
    float scale = max(magnitude.x, max(magnitude.y, magnitude.z));
    return scale > 0.0 ? normalize(direction / scale) : vec3(0.0);
}

bool reconstructAtmosphereRay(
    mat4 inverseViewProjection, bool perspective, vec2 ndc, float depth,
    float fogEnd, out AtmosphereRay ray
) {
    vec4 nearClip = inverseViewProjection * vec4(ndc, 0.0, 1.0);
    vec3 nearPoint = nearClip.xyz / nearClip.w;
    if (!atmosphereFinite(nearPoint) || !(depth >= 0.0 && depth <= 1.0)) return false;
    vec4 eye = inverseViewProjection[2];
    ray.origin = perspective ? eye.xyz / eye.w : nearPoint;
    ray.direction = atmosphereDirection(perspective ? nearPoint - ray.origin : eye.xyz);
    if (!atmosphereFinite(ray.origin) || dot(ray.direction, ray.direction) == 0.0) return false;
    ray.endDistance = fogEnd;
    if (depth < 1.0) {
        vec4 hit = inverseViewProjection * vec4(ndc, depth, 1.0);
        vec3 world = hit.xyz / hit.w;
        if (!atmosphereFinite(world)) return false;
        vec3 displacementQuarter = 0.25 * world - 0.25 * ray.origin;
        ray.endDistance = clamp(4.0 * dot(displacementQuarter, ray.direction), 0.0, fogEnd);
    }
    return true;
}

// The integrals are exact within a straight segment. Evaluate height relative
// to the base at quarter scale so large finite coordinates do not overflow.
float atmosphereOpticalDepth(AtmosphereMedium medium, AtmosphereRay ray, float start, float end) {
    float lengthOfSegment = max(end - start, 0.0);
    if (medium.density <= 0.0 || lengthOfSegment <= 0.0) return 0.0;
    if (medium.heightFalloff <= 0.0) return min(80.0, medium.density * lengthOfSegment);
    float relativeOrigin = 0.25 * ray.origin.y - 0.25 * medium.baseHeight;
    float altitude = fma(ray.direction.y, 0.25 * (ray.direction.y >= 0.0 ? start : end), relativeOrigin);
    float rise = abs(ray.direction.y) * (0.25 * lengthOfSegment);
    float tail = exp(-4.0 * (max(altitude, 0.0) * medium.heightFalloff));
    float above = rise > 0.0 ? clamp(1.0 + min(altitude, 0.0) / rise, 0.0, 1.0) : 1.0;
    float span = 4.0 * ((rise * above) * medium.heightFalloff);
    if (span > 1.0e20) {
        // At this span the exponential is zero. Cancel the distance first so
        // a subnormal inverse span cannot erase the finite optical depth.
        float belowDepth = (medium.density * lengthOfSegment) * (1.0 - above);
        float aboveDepth = (medium.density * tail) / (abs(ray.direction.y) * medium.heightFalloff);
        return min(80.0, belowDepth + aboveDepth);
    }
    float slopeMean = span < 0.001 ? 1.0 - 0.5 * span : (1.0 - exp(-span)) / span;
    float mean = mix(1.0, tail * slopeMean, above);
    return min(80.0, (medium.density * lengthOfSegment) * mean);
}

float atmosphereOpacity(float opticalDepth) {
    return opticalDepth < 0.001
        ? opticalDepth * (1.0 - 0.5 * opticalDepth)
        : 1.0 - exp(-opticalDepth);
}

float atmospherePhase(float cosine, float g) {
    float inner = 1.0 + g * g - 2.0 * g * clamp(cosine, -1.0, 1.0);
    return (1.0 - g * g) / (4.0 * ATMOSPHERE_PI * inner * sqrt(inner));
}

// Baseline forward attenuation for translucent particles, water, and other
// surfaces that are drawn after the opaque atmosphere composite.
vec3 attenuateThroughAtmosphere(
    vec3 source, AtmosphereMedium medium, AtmosphereRay ray, vec3 broadRadiance
) {
    float tau = atmosphereOpticalDepth(medium, ray, medium.startDistance, ray.endDistance);
    vec3 scattered = medium.tint * medium.scatteringIntensity * broadRadiance * atmosphereOpacity(tau);
    return atmosphereRadiance(scattered + exp(-tau) * source);
}

float atmosphereDepthWeight(float opaqueDistance, float sampleDistance) {
    float norm = max(0.10, 0.02 * opaqueDistance);
    float relative = min(64.0, abs(opaqueDistance - sampleDistance) / norm);
    float variance = relative * relative;
    return 1.0 / (1.0 + variance * variance);
}

#endif
