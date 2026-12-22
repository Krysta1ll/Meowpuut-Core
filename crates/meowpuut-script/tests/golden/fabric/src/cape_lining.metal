#include <metal_stdlib>
using namespace metal;
float4 f_dots(float2 v_uv, float mew_dk) {
    float v_d = length((fract((v_uv / 1.2)) - float2(0.5)));
    return mix(float4(0.95686275, 0.9411765, 0.9019608, 1.0), float4(0.8901961, 0.69803923, 0.23529412, 1.0), float4(step(0.22, v_d)));
}
float4 mew_fabric_color(float2 uv, float2 panel_uv, float panel, float side, float cat) {
    return clamp(f_dots(uv, 0.0), 0.0, 1.0);
}
float mew_fabric_relief(float2 uv, float2 panel_uv, float panel, float side, float cat) {
    return 0.0;
}
