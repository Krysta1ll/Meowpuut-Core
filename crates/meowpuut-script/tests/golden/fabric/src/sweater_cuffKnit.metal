#include <metal_stdlib>
using namespace metal;
float4 mew_shade(float4 c, float k) { k = clamp(k, -1.0, 1.0); return float4(mix(c.xyz, float3(k > 0.0 ? 1.0 : 0.0), abs(k)), c.w); }
float4 f_stripes(float2 v_uv, float v_side, float mew_dk) {
    float v_band = step(0.5, fract((v_uv.y / 1.6)));
    float4 v_base = mix(float4(0.94509804, 0.9019608, 0.8235294, 1.0), float4(0.78431374, 0.33333334, 0.23921569, 1.0), float4(v_band));
    return ((v_side > 0.5) ? mew_shade(float4(0.94509804, 0.9019608, 0.8235294, 1.0), (-0.08)) : v_base);
}
float f_rib(float2 v_uv, float mew_dk) {
    return (0.5 + (0.5 * sin((((v_uv.x * 3.14159) * 2.0) / 0.35))));
}
float4 mew_fabric_color(float2 uv, float2 panel_uv, float panel, float side, float cat) {
    return clamp(f_stripes(uv, side, 0.0), 0.0, 1.0);
}
float mew_fabric_relief(float2 uv, float2 panel_uv, float panel, float side, float cat) {
    return clamp(f_rib(uv, 0.0), 0.0, 1.0);
}
