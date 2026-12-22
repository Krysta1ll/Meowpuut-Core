#include <metal_stdlib>
using namespace metal;
float4 f_sock(float2 v_panelUV, float mew_dk) {
    return ((v_panelUV.y > 0.78) ? float4(0.9490196, 0.93333334, 0.9019608, 1.0) : float4(0.47843137, 0.6039216, 0.41960785, 1.0));
}
float f_rib(float2 v_uv, float mew_dk) {
    return (0.5 + (0.5 * sin(((v_uv.x * 6.28318) / 0.3))));
}
float4 mew_fabric_color(float2 uv, float2 panel_uv, float panel, float side, float cat) {
    return clamp(f_sock(panel_uv, 0.0), 0.0, 1.0);
}
float mew_fabric_relief(float2 uv, float2 panel_uv, float panel, float side, float cat) {
    return clamp(f_rib(uv, 0.0), 0.0, 1.0);
}
