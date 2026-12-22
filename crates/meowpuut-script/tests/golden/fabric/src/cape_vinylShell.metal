#include <metal_stdlib>
using namespace metal;
float4 f_rain(float2 v_uv, float v_side, float mew_dk) {
    return ((v_side > 0.5) ? float4(0.9098039, 0.8862745, 0.83137256, 1.0) : float4(0.8901961, 0.69803923, 0.23529412, 1.0));
}
float4 mew_fabric_color(float2 uv, float2 panel_uv, float panel, float side, float cat) {
    return clamp(f_rain(uv, side, 0.0), 0.0, 1.0);
}
float mew_fabric_relief(float2 uv, float2 panel_uv, float panel, float side, float cat) {
    return 0.0;
}
