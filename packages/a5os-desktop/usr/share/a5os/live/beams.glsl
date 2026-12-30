vec2 v = p - vec2(-0.30, -0.95);
float a = atan(v.x, v.y);
float r = length(v);
float l = noise(vec2(a * 7.0 + t * 0.060, 3.0)) * 0.6 + noise(vec2(a * 15.0 - t * 0.085, 9.0)) * 0.4;
l = smoothstep(0.34, 0.86, l);
col = mix(A, mix(A, B, 0.55), smoothstep(1.7, 0.4, r));
col = mix(col, mix(B, C, smoothstep(1.3, 0.3, r)), l * smoothstep(1.85, 0.35, r) * 0.80);
float m = 0.0;
for (int i = 0; i < 2; i++) {
    float k = float(i);
    vec2 q = p * (9.0 + k * 6.0) + vec2(t * 0.09, -t * (0.12 + 0.05 * k));
    vec2 n = floor(q);
    vec2 o = fract(q) - 0.2 - 0.6 * vec2(hash(n), hash(n + 9.1));
    m += smoothstep(0.050, 0.0, length(o)) * step(0.66, hash(n + 4.4)) * (0.5 + 0.5 * sin(t + hash(n) * 40.0));
}
col += C * m * (0.10 + 0.55 * l);
