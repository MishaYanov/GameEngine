// Both camera and shadow fragments use the same 128 x 128 pattern in mesh UV.
// Integer hashing avoids a texture binding and screen- or frame-relative noise.
bool surfaceDissolved(vec2 uv, float amount) {
    if (amount <= 0.0) return false;
    if (amount >= 1.0) return true;
    uvec2 cell = uvec2(floor(fract(uv) * 128.0));
    uint key = cell.x + 128u * cell.y + 1u;
    key ^= key >> 16u;
    key *= 0x7feb352du;
    key ^= key >> 15u;
    key *= 0x846ca68bu;
    key ^= key >> 16u;
    return float(key >> 8u) * (1.0 / 16777216.0) < amount;
}
