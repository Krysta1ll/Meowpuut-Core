#version 300 es
precision highp float;
vec4 f_check(vec2 v_uv, float mew_dk) {
    float v_a = step(0.5, fract((v_uv.x / 2.0)));
    float v_b = step(0.5, fract((v_uv.y / 2.0)));
    return mix(vec4(0.72156864, 0.26666668, 0.22745098, 1.0), vec4(0.5568628, 0.18431373, 0.16470589, 1.0), vec4((0.5 * (v_a + v_b))));
}
float f_twill(vec2 v_uv, float mew_dk) {
    return (0.5 + (0.5 * sin(((v_uv.x + v_uv.y) * 18.0))));
}
vec4 mew_fabric_color(vec2 uv, vec2 panel_uv, float panel, float side, float cat) {
    return clamp(f_check(uv, 0.0), 0.0, 1.0);
}
float mew_fabric_relief(vec2 uv, vec2 panel_uv, float panel, float side, float cat) {
    return clamp(f_twill(uv, 0.0), 0.0, 1.0);
}
