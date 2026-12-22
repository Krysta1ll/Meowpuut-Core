#version 300 es
precision highp float;
vec4 f_dots(vec2 v_uv, float mew_dk) {
    float v_d = length((fract((v_uv / 1.2)) - vec2(0.5)));
    return mix(vec4(0.95686275, 0.9411765, 0.9019608, 1.0), vec4(0.8901961, 0.69803923, 0.23529412, 1.0), vec4(step(0.22, v_d)));
}
vec4 mew_fabric_color(vec2 uv, vec2 panel_uv, float panel, float side, float cat) {
    return clamp(f_dots(uv, 0.0), 0.0, 1.0);
}
float mew_fabric_relief(vec2 uv, vec2 panel_uv, float panel, float side, float cat) {
    return 0.0;
}
