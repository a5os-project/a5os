col = mix(A, B, 0.10);
for (int i = 0; i < 7; i++) {
    float k = float(i);
    float y = -0.26 + k * 0.115 + (0.070 - k * 0.004) * sin(p.x * (1.8 + k * 0.12) + k * 0.7 + t * (0.20 + k * 0.025))
            + 0.020 * sin(p.x * 4.1 - k * 0.9 - t * 0.16);
    float d = p.y - y;
    float m = (k + 1.0) / 7.0;
    vec3 tone = m < 0.55 ? mix(A, B, m / 0.55) : mix(B, C, (m - 0.55) / 0.45);
    col *= 1.0 - 0.38 * exp(-max(-d, 0.0) / 0.030) * step(d, px);
    col = mix(col, tone * (1.0 - 0.14 * smoothstep(0.0, 0.2, d)), smoothstep(-px, px, d));
}
