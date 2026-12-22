#version 300 es
precision highp float;
vec4 mew_shade(vec4 c, float k) { k = clamp(k, -1.0, 1.0); return vec4(mix(c.xyz, vec3(k > 0.0 ? 1.0 : 0.0), abs(k)), c.w); }
vec4 f_stripes(vec2 v_uv, float v_side, float mew_dk) {
    float v_band = step(0.5, fract((v_uv.y / 1.6)));
    vec4 v_base = mix(vec4(0.94509804, 0.9019608, 0.8235294, 1.0), vec4(0.78431374, 0.33333334, 0.23921569, 1.0), vec4(v_band));
    return ((v_side > 0.5) ? mew_shade(vec4(0.94509804, 0.9019608, 0.8235294, 1.0), (-0.08)) : v_base);
}
float f_rib(vec2 v_uv, float mew_dk) {
    return (0.5 + (0.5 * sin((((v_uv.x * 3.14159) * 2.0) / 0.35))));
}
vec4 mew_fabric_color(vec2 uv, vec2 panel_uv, float panel, float side, float cat) {
    return clamp(f_stripes(uv, side, 0.0), 0.0, 1.0);
}
float mew_fabric_relief(vec2 uv, vec2 panel_uv, float panel, float side, float cat) {
    return clamp(f_rib(uv, 0.0), 0.0, 1.0);
}
