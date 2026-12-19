#version 450
#extension GL_GOOGLE_include_directive : require
#include "normal-map.glsl"
#include "atmosphere-medium.glsl"

layout(location = 0) in vec2 inUv;
layout(location = 1) in vec3 inNormal;
layout(location = 2) in vec3 inWorldPosition;
layout(location = 3) in vec4 inTint;
#ifndef FLOWING_WATER
layout(location = 4) in vec4 inTangent;
layout(location = 6) flat in vec4 inSurface; // saturation, restoration, dissolve, transparency
layout(location = 7) flat in vec3 inShading; // base texture, normal map, emission
layout(location = 8) flat in vec2 inReflection; // environment, planar
layout(location = 9) flat in uint inEffect;
#endif
layout(location = 5) in vec2 inNormalUv;

layout(location = 0) out vec4 outColor;

layout(set = 1, binding = 0)
uniform sampler2D textureSampler;
layout(set = 3, binding = 0) uniform sampler2D normalSampler;

struct Light {
	vec4 positionKind;
	vec4 directionRange;
	vec4 colorIntensity;
	vec4 coneCosines;
};
struct RestorationSphere {
	vec4 centerRadius;
	vec4 featherWeight;
};
layout(set = 0, binding = 1, std140)
uniform LightingUniform {
	vec4 ambientCount;
	Light lights[16];
	vec4 fogColorDensity;
	vec4 fogSettings;
	vec4 fogCameraOrigin;
	vec4 fogCameraForward;
	vec4 wetHorizonTime;
	vec4 wetZenithRain;
	uvec4 features;
	vec4 volumeTintDensity;
	vec4 volumeFalloffBaseStartEnd;
	vec4 volumeBroadRadiance;
	RestorationSphere restorationSpheres[8];
	vec4 reflectionSky; // yaw turns, energy, sky image and local image flags
	vec4 reflectionCenter; // xyz, influence
	vec4 reflectionExtents;
	vec4 reflectionPlane; // Y, camera side, active, capture
	vec4 reflectionViewport;
	uvec4 materialEffects[136]; // eight programs of one header and sixteen instructions
} lighting;

layout(set = 0, binding = 2, std140) uniform ShadowUniform {
	mat4 lightViewProjection;
	vec4 lightInfo;
	mat4 nearViewProjection;
	vec4 nearInfo;
	vec4 nearRange;
} shadow;

layout(set = 0, binding = 3) uniform sampler2D shadowDepth;
layout(set = 0, binding = 10) uniform sampler2D nearShadowDepth;

layout(push_constant, std430)
uniform ModelPushConstants {
	mat4 model;
	vec4 baseColorFactor;
	uvec4 flags;
	vec4 emissiveFactor;
} modelData;

// Quadratic B-spline weights are continuous when the nearest texel changes.
// They sum to one for every offset between -0.5 and 0.5 texels.
vec3 quadraticWeights(float offset) {
	float left = 0.5 - offset;
	float right = 0.5 + offset;
	return vec3(0.5 * left * left, 0.75 - offset * offset, 0.5 * right * right);
}

// Keep the direct light visible outside the map and fade its last few texels.
float filteredDirectionalVisibility(mat4 projection, sampler2D depthMap, vec2 inverseExtent,
		float cosine, vec3 receiverNormal) {
	vec3 clip = (projection * vec4(inWorldPosition, 1.0)).xyz;
	vec2 uv = clip.xy * 0.5 + 0.5;
	vec2 edge = min(uv, 1.0 - uv);
	if (min(edge.x, edge.y) <= 0.0 || clip.z <= 0.0 || clip.z >= 1.0) return 1.0;
	// Fit the comparison plane to the receiver at each actual texel center.
	// A fixed depth for all PCF taps makes long, shallow slopes shadow themselves.
	mat3 basis = transpose(mat3(projection));
	vec3 lightPlane = vec3(
		dot(receiverNormal, basis[0]) / dot(basis[0], basis[0]),
		dot(receiverNormal, basis[1]) / dot(basis[1], basis[1]),
		dot(receiverNormal, basis[2]) / dot(basis[2], basis[2]));
	vec2 gradient = abs(lightPlane.z) > 1e-6 ? -2.0 * lightPlane.xy / lightPlane.z : vec2(0.0);
	float bias = mix(0.00040, 0.00014, clamp(cosine, 0.0, 1.0));
	vec2 texelPosition = uv / inverseExtent;
	ivec2 center = ivec2(texelPosition);
	vec2 fraction = fract(texelPosition) - 0.5;
	vec3 xWeights = quadraticWeights(fraction.x);
	vec3 yWeights = quadraticWeights(fraction.y);
	ivec2 extent = textureSize(depthMap, 0);
	float visibility = 0.0;
	for (int y = -1; y <= 1; ++y) {
		for (int x = -1; x <= 1; ++x) {
			ivec2 pixel = center + ivec2(x, y);
			float weight = xWeights[x + 1] * yWeights[y + 1];
			if (any(lessThan(pixel, ivec2(0))) || any(greaterThanEqual(pixel, extent))) {
				visibility += weight;
				continue;
			}
			vec2 sampleUv = (vec2(pixel) + 0.5) * inverseExtent;
			float correction = clamp(dot(gradient, sampleUv - uv), -0.004, 0.004);
			float nearest = texelFetch(depthMap, pixel, 0).r;
			visibility += weight * step(clip.z + correction - bias, nearest);
		}
	}
	float fade = smoothstep(0.0, 8.0 * inverseExtent.x, min(edge.x, edge.y));
	return mix(1.0, visibility, fade);
}

float directionalVisibility(float cosine, vec3 receiverNormal) {
	float farWeight = 1.0;
	if (shadow.nearInfo.w > 0.0) {
		float receiverDistance = length(inWorldPosition - shadow.nearInfo.xyz);
		farWeight = smoothstep(shadow.nearRange.x, shadow.nearRange.y, receiverDistance);
	}
	float nearVisibility = 1.0;
	float farVisibility = 1.0;
	if (farWeight < 1.0) {
		nearVisibility = filteredDirectionalVisibility(shadow.nearViewProjection,
			nearShadowDepth, vec2(shadow.nearInfo.w), cosine, receiverNormal);
	}
	if (farWeight > 0.0) {
		farVisibility = filteredDirectionalVisibility(shadow.lightViewProjection,
			shadowDepth, shadow.lightInfo.yz, cosine, receiverNormal);
	}
	return mix(nearVisibility, farVisibility, farWeight);
}

// Integrate an exponential height profile along the visible part of the ray.
vec3 applyFog(vec3 surfaceColor) {
	float density = lighting.fogColorDensity.w;
	if (density <= 0.0) return surfaceColor;
	vec3 ray = inWorldPosition - lighting.fogCameraOrigin.xyz;
	if (dot(lighting.fogCameraForward.xyz, lighting.fogCameraForward.xyz) > 0.5) {
		vec3 forward = lighting.fogCameraForward.xyz;
		ray = forward * max(dot(forward, ray), 0.0);
	}
	float distance = length(ray);
	float start = lighting.fogSettings.z;
	if (distance <= start) return surfaceColor;

	float base = lighting.fogSettings.x;
	float falloff = lighting.fogSettings.y;
	float h0 = inWorldPosition.y - ray.y * (1.0 - start / distance) - base;
	float h1 = inWorldPosition.y - base;
	float low = min(h0, h1);
	float high = max(h0, h1);
	float meanDensity = 1.0;
	if (high > 0.0 && falloff > 0.0) {
		float altitude = max(low, 0.0);
		float span = (high - altitude) * falloff;
		float integral = span > 1e-3 ? (1.0 - exp(-span)) / span : 1.0 - 0.5 * span;
		float aboveBase = low < 0.0 ? high / (high - low) : 1.0;
		meanDensity = mix(1.0, exp(-altitude * falloff) * integral, aboveBase);
	}
	float opacity = 1.0 - exp(-density * (distance - start) * meanDensity);
	return mix(surfaceColor, lighting.fogColorDensity.rgb, opacity);
}

vec3 applyForwardAtmosphere(vec3 source) {
	if (lighting.volumeTintDensity.w <= 0.0) return source;
	vec3 origin = lighting.fogCameraOrigin.xyz;
	vec3 offset = inWorldPosition - origin;
	vec3 direction = lighting.fogCameraForward.xyz;
	float distance;
	if (dot(direction, direction) > 0.5) {
		distance = dot(offset, direction);
		origin = inWorldPosition - direction * distance;
	} else {
		direction = atmosphereDirection(offset);
		distance = dot(offset, direction);
	}
	if (!atmosphereFinite(origin) || !(distance > 0.0)) return source;
	AtmosphereMedium medium = AtmosphereMedium(lighting.volumeTintDensity.rgb, lighting.volumeTintDensity.w,
		lighting.volumeFalloffBaseStartEnd.x, lighting.volumeFalloffBaseStartEnd.y,
		lighting.volumeFalloffBaseStartEnd.z, lighting.volumeFalloffBaseStartEnd.w, 1.0, 0.0);
	AtmosphereRay ray = AtmosphereRay(origin, direction, min(distance, medium.endDistance));
	return attenuateThroughAtmosphere(source, medium, ray, lighting.volumeBroadRadiance.rgb);
}

#ifdef FLOWING_WATER
#include "water-surface.glsl"
layout(early_fragment_tests) in;
void main() {
	outColor = flowingWater();
	outColor.rgb = applyForwardAtmosphere(outColor.rgb);
}
#else
#include "local-shadow.glsl"
#include "probe-grid.glsl"
#include "wet-surface.glsl"
#include "surface-coverage.glsl"
#include "reflection.glsl"
#include "material-effect.glsl"
#ifdef PHYSICALLY_BASED
#include "metallic-roughness.glsl"
#endif

// Albedo is linear here. Lighting, emission and atmosphere keep their own colors.
vec3 saturateAlbedo(vec3 albedo) {
	if (inSurface.x == 1.0) return albedo;
	float luminance = dot(albedo, vec3(0.2126, 0.7152, 0.0722));
	return mix(vec3(luminance), albedo, inSurface.x);
}

float restorationWeight() {
	float weight = inSurface.y;
	uint count = min(lighting.features.y, 8u);
	for (uint i = 0u; i < count; ++i) {
		RestorationSphere sphere = lighting.restorationSpheres[i];
		float strength = sphere.featherWeight.y;
		if (strength <= weight) continue;
		float inward = sphere.centerRadius.w - distance(inWorldPosition, sphere.centerRadius.xyz);
		if (inward < 0.0) continue;
		float feather = sphere.featherWeight.x;
		if (feather > 0.0) strength *= smoothstep(0.0, feather, inward);
		weight = max(weight, strength);
	}
	return weight;
}

void main() {
	if ((modelData.flags.x & 64u) != 0u) {
		float distance = abs(inUv.x) + abs(inUv.y);
		if (distance > 1.0) discard;
		outColor = distance > 0.70 ? vec4(0.025, 0.025, 0.025, 1.0) : vec4(1.0, 0.70, 0.23, 1.0);
		return;
	}
	if ((modelData.flags.x & 128u) != 0u) {
		// A quiet, directional editor light makes the occluding surface readable.
		vec3 normal = length(inNormal) > 1e-8 ? normalize(inNormal) : vec3(0.0, 1.0, 0.0);
		if (!gl_FrontFacing) normal = -normal;
		float light = max(dot(normal, normalize(vec3(-0.45, 0.82, 0.35))), 0.0);
		outColor = vec4(mix(vec3(0.035, 0.045, 0.064), vec3(0.113, 0.145, 0.193), light), 1.0);
		return;
	}
	if ((modelData.flags.x & 32u) != 0u) {
		// Reciprocal clip W gives camera distance for a perspective viewport.
		float distance = 1.0 / max(gl_FragCoord.w, 1e-6);
		float proximity = 1.0 - smoothstep(4.0, 60.0, distance);
		vec3 edge = mix(vec3(0.24, 0.34, 0.48), vec3(0.48, 0.67, 0.89), proximity);
		outColor = vec4(edge, 1.0);
		return;
	}
	// Evaluate derivatives before the alpha mask diverges across the fragment quad.
	vec3 receiverNormal = cross(dFdx(inWorldPosition), dFdy(inWorldPosition));
	vec2 normalDx = dFdx(inNormalUv);
	vec2 normalDy = dFdy(inNormalUv);
#ifdef PHYSICALLY_BASED
	vec2 surfaceDx = dFdx(inUv);
	vec2 surfaceDy = dFdy(inUv);
#endif
	if ((modelData.flags.x & 4096u) != 0u) {
		outColor = wetFilm(dFdx(inWorldPosition.xz), dFdy(inWorldPosition.xz));
		return;
	}
	vec2 colorUv = inUv;
	bool particleOpacity = (modelData.flags.x & (1u << 30)) != 0u;
	bool alphaTest = (modelData.flags.x & 256u) != 0u;
	bool bitmap = (modelData.flags.x & (2u | 8u)) != 0u;
	bool legacyVertexColor = (modelData.flags.x & 4u) != 0u && (!particleOpacity || alphaTest);
	if (bitmap || legacyVertexColor) {
		// Legacy cutout sprites and bitmap text keep their original point sampling.
		vec2 size = vec2(textureSize(textureSampler, 0));
		colorUv = (floor(inUv * size) + 0.5) / size;
	}
	vec4 texel = texture(textureSampler, colorUv);
	if (inShading.x != 1.0) texel.rgb = mix(vec3(1.0), texel.rgb, inShading.x);
	outColor = texel * inTint;
	if (alphaTest) {
		bool maskedMaterial = (modelData.flags.x & 512u) != 0u;
		float cutoff = maskedMaterial ? uintBitsToFloat(modelData.flags.w) : 0.5;
		if ((particleOpacity ? texel.a : outColor.a) < cutoff) discard;
		if (particleOpacity) outColor.a = inTint.a;
		else if (maskedMaterial) outColor.a = 1.0;
	}
	if (surfaceDissolved(inUv, inSurface.z)) discard;
	if (lighting.reflectionPlane.w > 0.0) {
		// Clip the back of the mirror and all mirror receivers. Derivatives for
		// cutouts and mapped materials were evaluated before the discard.
		float side = (inWorldPosition.y - lighting.reflectionPlane.x) * lighting.reflectionPlane.y;
		if (side <= 0.0 || inReflection.y > 0.0) discard;
	}
	// Diagnostics run after alpha testing, before material tint, fog and emissive.
	uint diagnostic = (modelData.flags.x >> 19u) & 7u;
	float parameter = float((modelData.flags.x >> 22u) & 255u);
	if (diagnostic == 1u) {
		vec3 normal = length(inNormal) > 1e-8 ? normalize(inNormal) : vec3(0.0);
		outColor = vec4(0.5 + 0.5 * normal, 1.0);
		return;
	}
	if (diagnostic == 2u || diagnostic == 4u) {
		// Derivatives give the triangle plane even on smooth-shaded terrain.
		// Orient it using the authored normal so ceilings stay distinct from floors.
		vec3 face = receiverNormal * (dot(receiverNormal, inNormal) < 0.0 ? -1.0 : 1.0);
		face = length(face) > 1e-12 ? normalize(face) : vec3(0.0, -1.0, 0.0);
		// A fixed light keeps adjacent walls legible independently of scene lighting.
		float shade = 0.60 + 0.40 * dot(face, normalize(vec3(0.65, 0.70, -0.42)));
		vec3 color;
		if (diagnostic == 2u) {
			// Derivative roundoff can flip the sign on perfectly vertical walls.
			// This tolerance only affects the underside tint, never the slope limit.
			color = face.y < -0.001 ? vec3(0.17, 0.08, 0.24)
				: face.y + 1e-5 >= cos(radians(parameter)) ? vec3(0.04, 0.64, 0.32) : vec3(1.0, 0.19, 0.025);
		} else {
			float t = clamp(parameter / 16.0, 0.0, 1.0);
			vec3 cool = vec3(0.025, 0.18, 0.8);
			vec3 mid = vec3(0.12, 0.85, 0.38);
			vec3 hot = vec3(1.0, 0.07, 0.015);
			color = t < 0.5 ? mix(cool, mid, t * 2.0) : mix(mid, hot, t * 2.0 - 1.0);
		}
		outColor = vec4(color * shade, 1.0);
		return;
	}
	if (diagnostic == 5u) {
		// Depth is disabled. Add a fixed contribution for each covered mesh fragment.
		// Red saturates at four layers, green at sixteen and blue at sixty-four.
		outColor = vec4(0.25, 0.0625, 0.015625, 1.0);
		return;
	}
	if (diagnostic == 3u && (modelData.flags.x & 1u) != 0u) {
		outColor = vec4(0.0, 0.0, 0.0, 1.0);
		return;
	}
	if ((modelData.flags.x & 2048u) != 0u) {
		return;
	}
#ifdef PHYSICALLY_BASED
	PbrSurface surface = resolvePbrSurface(outColor.rgb, inUv, surfaceDx, surfaceDy);
	surface.baseColor = saturateAlbedo(surface.baseColor);
	surface.emission *= inShading.z;
	if (inEffect != 0u) applyMaterialEffect(surface.baseColor, surface.emission);
	outColor.rgb = surface.baseColor;
#else
	vec3 emission = modelData.emissiveFactor.rgb * inShading.z;
	if ((modelData.flags.x & (2u | 4u | 8u | (1u << 30))) == 0u) {
		outColor.rgb = saturateAlbedo(outColor.rgb);
		if (inEffect != 0u) applyMaterialEffect(outColor.rgb, emission);
	}
#endif
	if ((modelData.flags.x & 2u) != 0u) {
		// The bitmap atlas encodes coverage independently of the foreground tint.
		if (texel.r < 0.5) discard;
		outColor = vec4(inNormal * inTint.rgb, 1.0);
	} else if ((modelData.flags.x & 4u) != 0u) {
		outColor.rgb *= inNormal;
	} else if ((modelData.flags.x & 1u) == 0u) {
		vec3 normal = length(inNormal) > 1e-8 ? normalize(inNormal) : vec3(0,0,1);
		if (inShading.y > 0.0 && (modelData.flags.x & NORMAL_MAP_FLAG) != 0u && abs(inTangent.w) > 0.5) {
			vec3 sampleNormal = textureGrad(normalSampler, inNormalUv, normalDx, normalDy).rgb;
			normal = mappedNormal(normal, inTangent, sampleNormal, modelData.emissiveFactor.w * inShading.y);
		}
		if (!gl_FrontFacing) normal = -normal;
		vec3 indirect = lighting.ambientCount.rgb;
		if (lighting.features.x != 0u) {
			indirect = probeIndirect(inWorldPosition, indirect);
		}
#ifdef PHYSICALLY_BASED
		vec3 radiance = pbrIndirect(surface, indirect);
		vec3 view = surfaceView(normal);
#else
		vec3 irradiance = indirect;
#endif
		vec3 diffuseLight = indirect;
		int count = clamp(int(lighting.ambientCount.w), 0, 16);
		for (int i = 0; i < count; ++i) {
			Light light = lighting.lights[i];
			vec3 toLight;
			float attenuation = 1.0;
			if (light.positionKind.w < 0.5) {
				toLight = -light.directionRange.xyz;
			} else {
				vec3 delta = light.positionKind.xyz - inWorldPosition;
				float distance = length(delta);
				toLight = distance > 1e-8 ? delta / distance : normal;
				float falloff = max(1.0 - distance / light.directionRange.w, 0.0);
				attenuation = falloff * falloff;
				if (light.positionKind.w > 1.5)
					attenuation *= spotConeAttenuation(light.directionRange.xyz, -toLight, light.coneCosines.xy);
			}
			float cosine = max(dot(normal, toLight), 0.0);
			if (cosine > 0.0 && i + 1 == int(shadow.lightInfo.x)) {
				float receiverLen2 = dot(receiverNormal, receiverNormal);
				float slopeCosine = receiverLen2 > 1e-12
					? abs(dot(receiverNormal, toLight)) * inversesqrt(receiverLen2) : 1.0;
				attenuation *= directionalVisibility(slopeCosine, receiverNormal);
			}
			if (cosine > 0.0 && attenuation > 0.0 && light.positionKind.w > 0.5)
				attenuation *= localShadowVisibility(i, inWorldPosition, normal, cosine);
			vec3 incoming = light.colorIntensity.rgb * light.colorIntensity.w * attenuation;
			if (diagnostic == 3u) diffuseLight += incoming * cosine;
#ifdef PHYSICALLY_BASED
			radiance += pbrDirect(surface, normal, view, toLight) * incoming;
#else
			irradiance += incoming * cosine;
#endif
		}
		if (diagnostic == 3u) {
			outColor = vec4(diffuseLight / (vec3(1.0) + diffuseLight), 1.0);
			return;
		}
#ifdef PHYSICALLY_BASED
		outColor.rgb = radiance;
		if (reflectsLight()) {
			vec3 f0 = mix(vec3(0.04), surface.baseColor, surface.metallic);
			outColor.rgb = reflectSurface(radiance - surface.emission, normal, view, f0,
				surface.roughness) + surface.emission;
		}
	} else {
		outColor.rgb += surface.emission;
#else
		outColor.rgb *= irradiance;
		if (reflectsLight()) {
			outColor.rgb = reflectSurface(outColor.rgb, normal, surfaceView(normal), vec3(0.04), 0.0);
		}
#endif
	}
	if ((modelData.flags.x & (2u | 4u | 8u)) == 0u) {
#ifdef PHYSICALLY_BASED
		outColor.rgb = applyFog(outColor.rgb);
#else
		outColor.rgb = applyFog(outColor.rgb + emission);
#endif
	}
	if (inSurface.w > 0.0 || (modelData.flags.x & (1u << 18u)) != 0u) {
		outColor.rgb = applyForwardAtmosphere(outColor.rgb);
	}
	// After cutout rejection the opaque HDR attachment can carry the remaining
	// global saturation influence. Sky and clear use one. Source-over water,
	// wet film and particles keep their alpha and attenuate restoration below.
	if (lighting.reflectionPlane.w > 0.0) {
		outColor.a = 1.0;
	} else if (inSurface.w > 0.0) {
		outColor.a = clamp(outColor.a, 0.0, 1.0) * (1.0 - inSurface.w);
	} else if (lighting.features.z != 0u && !bitmap && !particleOpacity) {
		outColor.a = 1.0 - restorationWeight();
	}
}
#endif
