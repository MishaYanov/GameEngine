layout(set = 0, binding = 7) uniform sampler2D environmentImage;
layout(set = 0, binding = 8) uniform sampler2D probeImage;
layout(set = 0, binding = 9) uniform sampler2D planarImage;

vec3 surfaceView(vec3 normal) {
    vec3 forward = lighting.fogCameraForward.xyz;
    if (dot(forward, forward) > 0.5) return -forward;
    vec3 toEye = lighting.fogCameraOrigin.xyz - inWorldPosition;
    return dot(toEye, toEye) > 1e-10 ? normalize(toEye) : normal;
}

bool reflectsLight() {
    return lighting.reflectionPlane.w == 0.0
        && (inReflection.x > 0.0 || (inReflection.y > 0.0 && lighting.reflectionPlane.z > 0.0));
}

// Match the sky pass longitude convention. Clamp latitude at the pole texels.
vec3 panoramaSample(sampler2D image, vec3 ray, float yaw, float roughness) {
    const float pi = 3.14159265359;
    float longitude = dot(ray.xz, ray.xz) > 1e-12 ? atan(ray.x, -ray.z) / (2.0 * pi) : 0.0;
    float halfTexel = 0.5 / float(textureSize(image, 0).y);
    vec2 uv = vec2(fract(0.5 + longitude - yaw),
        clamp(acos(clamp(ray.y, -1.0, 1.0)) / pi, halfTexel, 1.0 - halfTexel));
    return textureLod(image, uv, roughness * float(textureQueryLevels(image) - 1)).rgb;
}

vec3 environmentRadiance(vec3 ray, float roughness) {
    float t = smoothstep(0.0, 1.0, ray.y);
    vec3 horizon = lighting.wetHorizonTime.rgb;
    vec3 zenith = lighting.wetZenithRain.rgb;
    if (lighting.reflectionSky.z == 0.0) return mix(horizon, zenith, t);
    // Both sky colors already include the authored exposure.
    vec3 tint = mix(horizon / vec3(0.30, 0.46, 0.65), zenith / vec3(0.035, 0.075, 0.18), t);
    vec3 sampleColor = panoramaSample(environmentImage, ray, lighting.reflectionSky.x, roughness);
    return sampleColor * min(tint, vec3(3.0 * lighting.reflectionSky.y));
}

vec3 projectedEnvironment(vec3 ray, float roughness) {
    vec3 sky = environmentRadiance(ray, roughness);
    if (lighting.reflectionCenter.w <= 0.0) return sky;
    vec3 halfSize = lighting.reflectionExtents.xyz;
    vec3 local = inWorldPosition - lighting.reflectionCenter.xyz;
    if (!all(lessThan(abs(local), halfSize))) return sky;
    // Project the ray to the first exit face of the local capture box.
    vec3 signRay = mix(vec3(-1.0), vec3(1.0), greaterThanEqual(ray, vec3(0.0)));
    vec3 time = (halfSize - local * signRay) / max(abs(ray), vec3(1e-8));
    vec3 hit = local + ray * min(min(time.x, time.y), time.z);
    float len2 = dot(hit, hit);
    if (!(len2 > 1e-12) || isinf(len2)) return sky;
    vec3 corrected = hit * inversesqrt(len2);
    vec3 probe = lighting.reflectionSky.w > 0.0
        ? panoramaSample(probeImage, corrected, 0.0, roughness)
        : environmentRadiance(corrected, roughness);
    vec3 edge = abs(local) / halfSize;
    float fade = 1.0 - smoothstep(0.9, 1.0, max(max(edge.x, edge.y), edge.z));
    return mix(sky, probe, fade * lighting.reflectionCenter.w);
}

vec3 reflectSurface(vec3 lit, vec3 normal, vec3 view, vec3 f0, float roughness) {
    vec3 ray = reflect(-view, normal);
    vec3 environment = projectedEnvironment(ray, roughness);
    float grazing = 1.0 - clamp(dot(normal, view), 0.0, 1.0);
    vec3 fresnel = mix(f0, vec3(1.0), grazing * grazing * grazing * grazing * grazing);
    vec3 reflected = mix(lit, environment, inReflection.x * fresnel * (1.0 - 0.8 * roughness * roughness));
    if (inReflection.y > 0.0 && lighting.reflectionPlane.z > 0.0) {
        // A point on the plane projects to the same NDC in both views. The
        // captured RGB already includes coverage from linear filtering at edges.
        vec2 uv = (gl_FragCoord.xy - lighting.reflectionViewport.xy) * lighting.reflectionViewport.zw;
        vec4 captured = textureLod(planarImage, uv, 0.0);
        reflected = mix(reflected, captured.rgb + environment * (1.0 - captured.a), inReflection.y);
    }
    return reflected;
}
