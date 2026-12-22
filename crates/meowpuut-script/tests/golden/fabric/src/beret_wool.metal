#include <metal_stdlib>
using namespace metal;
float mew_hash(float n) { float s = sin(n) * 43758.5453123; return s - floor(s); }
float mew_h2(float x, float y) { return mew_hash(x * 127.1 + y * 311.7); }
float mew_noise2(float2 p) { float ix = floor(p.x); float iy = floor(p.y); float fx = p.x - ix; float fy = p.y - iy; float ux = fx * fx * (3.0 - 2.0 * fx); float uy = fy * fy * (3.0 - 2.0 * fy); float b = mew_h2(ix, iy) * (1.0 - ux) + mew_h2(ix + 1.0, iy) * ux; float t = mew_h2(ix, iy + 1.0) * (1.0 - ux) + mew_h2(ix + 1.0, iy + 1.0) * ux; return b * (1.0 - uy) + t * uy; }
float4 f_felt(float2 v_uv, float mew_dk) {
    return mix(float4(0.35686275, 0.43137255, 0.54901963, 1.0), float4(0.4, 0.4745098, 0.6039216, 1.0), float4((mew_noise2((v_uv * 0.8)) * 0.5)));
}
float f_nap(float2 v_uv, float mew_dk) {
    return mew_noise2((v_uv * 6.0));
}
float4 mew_fabric_color(float2 uv, float2 panel_uv, float panel, float side, float cat) {
    return clamp(f_felt(uv, 0.0), 0.0, 1.0);
}
float mew_fabric_relief(float2 uv, float2 panel_uv, float panel, float side, float cat) {
    return clamp(f_nap(uv, 0.0), 0.0, 1.0);
}
