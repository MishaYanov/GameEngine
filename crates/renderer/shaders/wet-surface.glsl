// Translucent film on authored receivers. Base RGB is a reflection panorama and
// alpha is film coverage. Normal UVs and surface UVs are expressed in metres.
vec2 dropHash(vec2 cell) {
    vec3 p = fract(vec3(cell.xyx) * vec3(.1031, .1030, .0973));
    p += dot(p, p.yzx + 33.33);
    return fract((p.xx + p.yz) * p.zy);
}

// One wave packet, contained within its cell. A second offset grid breaks up spacing.
vec3 dropWave(vec2 uv, float time, float footprint) {
    vec2 random = dropHash(floor(uv));
    vec2 delta = fract(uv) - mix(vec2(.30), vec2(.70), random);
    float radius = length(delta);
    float age = fract(time + random.x * 3.71 + random.y * 2.43);
    float front = .027 + age * .52;
    float band = radius - front;
    float envelope = (1.0 - smoothstep(.23, .55, age))
        * smoothstep(.002,.026,age) * exp(-band * band * 850.0);
    float resolved = 1.0 - smoothstep(.012, .060, footprint);
    float slope = envelope * sin(band * 103.0) * resolved;
    return vec3(delta / max(radius, .002) * slope, max(slope, 0.0));
}

vec4 wetFilm(vec2 dx, vec2 dy) {
    float time = lighting.wetHorizonTime.w;
    float rain = lighting.wetZenithRain.w;
    vec2 surface = inWorldPosition.xz;
    vec2 maskUv = surface / 2.6;
    float cover = textureGrad(textureSampler, maskUv, dx / 2.6, dy / 2.6).a * inTint.a;
    if ((modelData.flags.x & 8192u) != 0u) cover *= smoothstep(0., 1., inUv.x);
    if (cover < .005) discard;

    float footprint = max(length(dx), length(dy));
    vec3 wave = vec3(0.0);
    if (rain > .001 && footprint < .055) {
        vec3 a = dropWave(surface * 1.85, time * 1.25, footprint * 1.85);
        const mat2 twist = mat2(.8,.6,-.6,.8);
        vec3 b = dropWave(twist * surface * 2.47 + vec2(.3,9.72), time, footprint * 2.47);
        wave = vec3(a.xy + transpose(twist) * b.xy * .76, a.z + .76 * b.z) * rain;
    }
    vec3 n = normalize(inNormal);
    if ((modelData.flags.x & NORMAL_MAP_FLAG) != 0u && abs(inTangent.w) > .5) {
        vec2 normalUv = inNormalUv * .87;
        vec3 packed = textureGrad(normalSampler, normalUv, dx * .87, dy * .87).rgb;
        n = mappedNormal(n, inTangent, packed, modelData.emissiveFactor.w);
    }
    // Perturb the actual receiver normal while keeping the horizontal direction of each ring.
    vec3 perturbation = vec3(wave.x, 0.0, wave.y);
    n = normalize(n + .23 * (perturbation - n * dot(perturbation, n)));
    vec3 toEye = lighting.fogCameraOrigin.xyz - inWorldPosition;
    if (dot(lighting.fogCameraForward.xyz, lighting.fogCameraForward.xyz) > .5)
        toEye = -lighting.fogCameraForward.xyz;
    vec3 view = normalize(toEye);
    float nv = clamp(dot(n, view), 0., 1.);
    vec3 reflected = reflect(-view, n);
    const float pi = 3.141592654;
    float longitude = dot(reflected.xz, reflected.xz) > .000001 ? atan(reflected.x, -reflected.z) : 0.;
    vec2 sampleUv = vec2(fract(.5 + longitude / (2.*pi)), clamp(acos(clamp(reflected.y,-1.,1.)) / pi, .002, .998));
    vec3 panorama = textureLod(textureSampler, sampleUv, 0.).rgb;
    vec3 sky = mix(lighting.wetHorizonTime.rgb,lighting.wetZenithRain.rgb,smoothstep(0.,1.,reflected.y));
    vec3 reflection = panorama + .09 * sky;
    float fresnel = .0204 + .9796 * pow(1.0 - nv, 5.0);
    vec3 glints = vec3(0.);
    for (int i=0; i<clamp(int(lighting.ambientCount.w),0,16); ++i) {
        Light light=lighting.lights[i];
        bool directional = light.positionKind.w < .5;
        vec3 toLight = directional ? -light.directionRange.xyz : light.positionKind.xyz-inWorldPosition;
        float len = length(toLight);
        vec3 l = toLight / max(len,.0001);
        float attenuation=directional ? 1. : pow(max(1.-len/light.directionRange.w,0.),2.);
        if (light.positionKind.w > 1.5)
            attenuation *= spotConeAttenuation(light.directionRange.xyz, -l, light.coneCosines.xy);
        float nl = dot(n,l);
        if (nl<=0. || attenuation<=0.) continue;
        if (directional && i+1 == int(shadow.lightInfo.x)) attenuation *= directionalVisibility(nl, normalize(inNormal));
        if (!directional) attenuation *= localShadowVisibility(i, inWorldPosition, normalize(inNormal), nl);
        vec3 h = l + view;
        float nh = max(dot(n,h*inversesqrt(max(dot(h,h),.00001))),0.);
        glints += light.colorIntensity.rgb * light.colorIntensity.w * attenuation * nl * pow(nh,88.) * 1.55;
    }
    float alpha = cover * (.33 + .58*fresnel);
    // Base-color blending preserves stone joints; only the reflected lobe brightens at grazing angles.
    vec3 film = reflection * (.56 + 1.8*fresnel) + glints;
    film += wave.z * (vec3(.028,.035,.041) + .18 * reflection);
    return vec4(applyFog(film),alpha);
}
