col = mix(A * 0.45, mix(A, B, 0.30), smoothstep(-0.6, 0.9, p.y + 0.25 * p.x));
float haze = drift(vec2(p.x * 1.5 + p.y * 1.1 + t * 0.010, (p.y - p.x * 0.45) * 3.0));
col = mix(col, B, 0.50 * smoothstep(0.35, 0.95, haze) * exp(-pow((p.y + 0.30 * p.x) / 0.36, 2.0)));
for (int i = 0; i < 3; i++) {
    float k = float(i);
    vec2 q = (p + vec2(t * (0.0030 + 0.0035 * k), t * 0.0012 * k)) * (30.0 - k * 8.0) + k * 31.0;
    vec2 n = floor(q);
    float h = hash(n + 1.3);
    vec2 o = fract(q) - 0.2 - 0.6 * vec2(hash(n + 5.0), hash(n + 8.0));
    float r = (0.030 + 0.045 * h * h) * (1.0 + 0.4 * k);
    float shine = 0.55 + 0.45 * sin(t * (0.6 + h) + h * 60.0);
    col += mix(vec3(1.0), C, h) * smoothstep(r, 0.0, length(o)) * step(0.72, hash(n + 2.2)) * shine;
}
