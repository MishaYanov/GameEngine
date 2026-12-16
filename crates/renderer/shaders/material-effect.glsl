// Version 1 of the engine-core material effect word format. The host validates
// all references before publication. Each slot and register also has a hard
// shader-side bound. No instruction can select a texture or alter control flow.
void applyMaterialEffect(inout vec3 base, inout vec3 emission) {
    uint activeCount = min(lighting.features.w & 255u, 8u);
    if (inEffect == 0u || inEffect > activeCount) return;
    uint start = min(inEffect - 1u, 7u) * 17u;
    uvec4 header = lighting.materialEffects[start];
    if (header.x == 0u || header.x > 16u || header.w != 0u) return;
    if ((header.y != 255u && header.y >= header.x) ||
        (header.z != 255u && header.z >= header.x)) return;
    vec3 registers[16];
    for (uint i = 0u; i < 16u; ++i) {
        if (i >= header.x) break;
        uvec4 word = lighting.materialEffects[start + 1u + i];
        uint op = word.x;
        if (op >= 7u && (word.y >= i || (op <= 9u && word.z >= i) ||
                         (op == 9u && word.w >= i))) return;
        uvec3 src = min(word.yzw, uvec3(15u));
        vec3 value;
        switch (op) {
            case 0u: value = uintBitsToFloat(word.yzw); break;
            case 1u: value = base; break;
            case 2u: value = vec3(inUv.x); break;
            case 3u: value = vec3(inUv.y); break;
            case 4u: value = vec3(lighting.wetHorizonTime.w); break;
            case 5u: value = vec3(inWorldPosition.y); break;
            case 6u: {
                float lengthSquared = dot(inNormal, inNormal);
                value = vec3(lengthSquared > 1e-12 ? inNormal.y * inversesqrt(lengthSquared) : 0.0);
                break;
            }
            case 7u: value = registers[src.x] + registers[src.y]; break;
            case 8u: value = registers[src.x] * registers[src.y]; break;
            case 9u: value = mix(registers[src.x], registers[src.y],
                                clamp(registers[src.z].x, 0.0, 1.0)); break;
            case 10u: value = sin(registers[src.x]); break;
            case 11u: value = clamp(registers[src.x], 0.0, 1.0); break;
            case 12u: value = vec3(1.0) - registers[src.x]; break;
            case 13u: value = fract(registers[src.x]); break;
            default: return;
        }
        value = mix(value, vec3(0.0), isnan(value));
        registers[i] = clamp(value, -65504.0, 65504.0);
    }
    if (header.y != 255u) base = clamp(registers[min(header.y, 15u)], 0.0, 1.0);
    if (header.z != 255u) emission = clamp(registers[min(header.z, 15u)], 0.0, 16.0);
}
