col = mix(A, B, 0.22);
col = mix(col, B, 0.95 * blob(p, vec2(-0.55 + 0.22 * sin(t * 0.21), -0.22 + 0.16 * cos(t * 0.17)), 0.62));
col = mix(col, C, 0.80 * blob(p, vec2(0.60 + 0.20 * cos(t * 0.19), 0.30 + 0.14 * sin(t * 0.23)), 0.50));
col = mix(col, A, 0.90 * blob(p, vec2(0.18 * sin(t * 0.13), 0.34 * cos(t * 0.11)), 0.46));
col = mix(col, mix(B, C, 0.45), 0.65 * blob(p, vec2(0.30 * cos(t * 0.15 + 2.0), -0.48 + 0.10 * sin(t * 0.2)), 0.40));
