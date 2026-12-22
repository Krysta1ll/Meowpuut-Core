#version 300 es
precision highp float;
vec4 f_rain(vec2 v_uv, float v_side, float mew_dk) {
    return ((v_side > 0.5) ? vec4(0.9098039, 0.8862745, 0.83137256, 1.0) : vec4(0.8901961, 0.69803923, 0.23529412, 1.0));
}
vec4 mew_fabric_color(vec2 uv, vec2 panel_uv, float panel, float side, float cat) {
    return clamp(f_rain(uv, side, 0.0), 0.0, 1.0);
}
float mew_fabric_relief(vec2 uv, vec2 panel_uv, float panel, float side, float cat) {
    return 0.0;
}
