#include <metal_stdlib>
using namespace metal;
float4 f_ribbon(float2 v_uv, float v_side, float mew_dk) {
    return ((v_side > 0.5) ? float4(0.8509804, 0.69803923, 0.2901961, 1.0) : float4(0.9411765, 0.8, 0.36078432, 1.0));
}
float4 mew_fabric_color(float2 uv, float2 panel_uv, float panel, float side, float cat) {
    return clamp(f_ribbon(uv, side, 0.0), 0.0, 1.0);
}
float mew_fabric_relief(float2 uv, float2 panel_uv, float panel, float side, float cat) {
    return 0.0;
}
