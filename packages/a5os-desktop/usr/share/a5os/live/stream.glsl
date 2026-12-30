float g = 0.0185;
float row = floor(p.y / g), y = (fract(p.y / g) - 0.5) * g;
col = mix(A * 0.75, A, smoothstep(0.9, 0.0, length(p)));
for (int i = 0; i < 2; i++) {
    float k = float(i);
    float h = hash(vec2(row, 5.0 + k * 9.0));
    float wide = 0.34 + 0.50 * h;
    float x = p.x + t * (0.030 + 0.075 * h) + h * 31.0;
    float n = floor(x / wide), f = (fract(x / wide) - 0.5) * wide;
    float q = hash(vec2(n, row + k * 57.0));
    float half_ = wide * (0.06 + 0.36 * q * q);
    float d = length(vec2(max(abs(f) - half_, 0.0), y)) - g * 0.20;
    float tail = smoothstep(half_, -half_, f);
    col = mix(col, mix(B, C, q), smoothstep(px, -px, d) * (0.10 + 0.75 * tail * q) * step(0.30, q));
}
