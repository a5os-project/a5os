float s = 0.0;
for (int i = 0; i < 7; i++) {
    float k = float(i);
    vec2 c = vec2(0.72 * sin(t * (0.050 + 0.011 * k) + k * 2.4), 0.40 * cos(t * (0.067 + 0.009 * k) + k * 1.7));
    float r = 0.150 + 0.050 * sin(k * 3.1);
    vec2 d = p - c;
    s += r * r / (dot(d, d) + 0.0025);
}
col = mix(A * 0.85, A, 0.5 - p.y);
for (int i = 0; i < 4; i++) {
    float k = float(i);
    float level = 0.95 + k * 0.42;
    float d = s - level;
    float edge = px * (2.0 + 9.0 * level);
    vec3 tone = k < 1.5 ? mix(A, B, 0.42 + 0.44 * k) : mix(B, C, (k - 1.0) * 0.42);
    col *= 1.0 - 0.26 * exp(-max(-d, 0.0) / 0.13) * step(d, 0.0);
    col = mix(col, tone, smoothstep(-edge, edge, d));
}
