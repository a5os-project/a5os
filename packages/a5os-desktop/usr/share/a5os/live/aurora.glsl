col = mix(A * 0.55, mix(A, B, 0.18), smoothstep(-0.5, 0.5, p.y));
for (int i = 0; i < 3; i++) {
    float k = float(i);
    float y = -0.10 + k * 0.17 + 0.085 * sin(p.x * (1.9 + k * 0.5) + k * 1.9 + t * 0.16) + 0.030 * sin(p.x * 5.1 + k - t * 0.21);
    float up = y - p.y;
    float ray = 0.45 + 0.75 * noise(vec2(p.x * 17.0 + sin(p.x * 3.0 + k + t * 0.2) * 2.5, t * 0.22 + k * 7.0));
    float light = up > 0.0 ? exp(-up / 0.15) : exp(up / 0.010);
    col += mix(C, B, smoothstep(0.0, 0.30, up)) * light * ray * (0.62 - k * 0.09);
}
col = 1.0 - exp(-col * 1.25);
