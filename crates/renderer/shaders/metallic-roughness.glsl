// Direct reflection for opaque and masked dielectric/metallic surfaces.
const float PBR_PI = 3.141592653589793;

layout(set = 3, binding = 1) uniform sampler2D metallicRoughnessMap;
layout(set = 3, binding = 2) uniform sampler2D occlusionMap;
layout(set = 3, binding = 3) uniform sampler2D emissiveMap;
layout(set = 3, binding = 4) uniform sampler2D weatheringMap;
layout(set = 3, binding = 5, std140) uniform PbrMaterialUniform {
    vec4 factors;
    vec4 emissiveFactor;
    vec4 weatheringColor;
    vec4 weatheringFactors;
    uvec4 mapFlags;
} pbr;

struct PbrSurface {
    vec3 baseColor;
    float metallic;
    float roughness;
    float occlusion;
    vec3 emission;
};

PbrSurface resolvePbrSurface(vec3 baseColor, vec2 uv, vec2 uvDx, vec2 uvDy) {
    PbrSurface surface;
    surface.baseColor = baseColor;
    surface.metallic = pbr.factors.x;
    surface.roughness = pbr.factors.y;
    surface.occlusion = 1.0;
    surface.emission = pbr.emissiveFactor.rgb;
    if (pbr.mapFlags.x != 0u) {
        vec2 roughnessMetallic = textureGrad(metallicRoughnessMap, uv, uvDx, uvDy).gb;
        surface.roughness *= roughnessMetallic.x;
        surface.metallic *= roughnessMetallic.y;
    }
    if (pbr.mapFlags.y != 0u) {
        float occlusion = textureGrad(occlusionMap, uv, uvDx, uvDy).r;
        surface.occlusion = mix(1.0, occlusion, pbr.factors.z);
    }
    if (pbr.mapFlags.z != 0u) {
        surface.emission *= textureGrad(emissiveMap, uv, uvDx, uvDy).rgb;
    }
    if (pbr.mapFlags.w != 0u) {
        float blend = textureGrad(weatheringMap, uv, uvDx, uvDy).r * pbr.weatheringFactors.z;
        surface.baseColor = mix(surface.baseColor, pbr.weatheringColor.rgb, blend);
        surface.metallic = mix(surface.metallic, pbr.weatheringFactors.x, blend);
        surface.roughness = mix(surface.roughness, pbr.weatheringFactors.y, blend);
    }
    return surface;
}

vec3 pbrFresnel(vec3 reflectance, float cosine) {
    float grazing = clamp(1.0 - cosine, 0.0, 1.0);
    float square = grazing * grazing;
    return reflectance + (1.0 - reflectance) * (square * square * grazing);
}

vec3 pbrDirect(PbrSurface surface, vec3 normal, vec3 view, vec3 light) {
    float normalView = max(dot(normal, view), 0.0);
    float normalLight = max(dot(normal, light), 0.0);
    if (normalView <= 0.0 || normalLight <= 0.0) return vec3(0.0);

    vec3 sum = view + light;
    vec3 halfway = sum * inversesqrt(max(dot(sum, sum), 1e-12));
    float normalHalf = clamp(dot(normal, halfway), 0.0, 1.0);
    float viewHalf = clamp(dot(view, halfway), 0.0, 1.0);
    float roughness = clamp(surface.roughness, 0.045, 1.0);
    float alpha = roughness * roughness;
    float alphaSquared = alpha * alpha;

    // Trowbridge–Reitz (GGX) distribution and correlated Smith visibility.
    float distributionTerm = mix(1.0, alphaSquared, normalHalf * normalHalf);
    float distribution = alphaSquared / max(PBR_PI * distributionTerm * distributionTerm, 1e-12);
    float viewMask = normalLight * sqrt(mix(alphaSquared, 1.0, normalView * normalView));
    float lightMask = normalView * sqrt(mix(alphaSquared, 1.0, normalLight * normalLight));
    float visibility = 0.5 / max(viewMask + lightMask, 1e-6);

    vec3 f0 = mix(vec3(0.04), surface.baseColor, surface.metallic);
    vec3 fresnel = pbrFresnel(f0, viewHalf);
    vec3 diffuse = ((1.0 - fresnel) * (1.0 - surface.metallic)) * surface.baseColor / PBR_PI;
    return (diffuse + fresnel * distribution * visibility) * normalLight;
}

vec3 pbrIndirect(PbrSurface surface, vec3 ambient) {
    return ambient * surface.baseColor * (1.0 - surface.metallic) * surface.occlusion + surface.emission;
}
