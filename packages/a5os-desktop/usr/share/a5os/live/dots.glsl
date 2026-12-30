float g = 0.030;
vec2 cell = floor(p / g) + 0.5, o = p - cell * g;
vec2 c = cell * g;
float w = drift(c * 1.9 + vec2(t * 0.09, -t * 0.06));
w = smoothstep(0.30, 0.86, w + 0.12 * sin(c.x * 3.0 + c.y * 4.0 - t * 0.5));
float r = g * mix(0.055, 0.34, w);
col = mix(A * 0.80, A, smoothstep(0.7, 0.0, length(p)));
col = mix(col, mix(mix(A, B, 0.55), C, w * w), smoothstep(px, -px, length(o) - r));
