// Shared by every live background. A scene fills `col` from
//   p   position from the center, in display heights, with y pointing down
//   t   seconds, already scaled by the chosen speed
//   px  height of one pixel, for clean edges
//   A, B, C  the colors from deep to bright
// GNOME Shell and the wallpaper picker both load these files. Keep to GLSL that
// desktop GL and GLES accept alike, without derivatives.
float hash(vec2 v) {
    v = fract(v * vec2(123.34, 456.21));
    v += dot(v, v + 45.32);
    return fract(v.x * v.y);
}
float noise(vec2 v) {
    vec2 i = floor(v), f = fract(v);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), f.x),
               mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), f.x), f.y);
}
float drift(vec2 v) {
    return noise(v) * 0.62 + noise(v * 2.1 + 17.3) * 0.38;
}
float blob(vec2 p, vec2 c, float r) {
    vec2 d = p - c;
    return exp(-dot(d, d) / (r * r));
}
