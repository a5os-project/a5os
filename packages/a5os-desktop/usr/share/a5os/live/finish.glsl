// Quiet the middle for the white mark and hide gradient bands with fine dither.
float centre = exp(-dot(p * vec2(1.0, 1.7), p * vec2(1.0, 1.7)) / 0.070);
col = mix(col, A, 1.7 * shade * centre) * (1.0 - 0.4 * shade * centre);
col += (hash(p * 917.0 + fract(t)) - 0.5) / 255.0;
col = clamp(col, 0.0, 1.0);
