#include <metal_stdlib>
using namespace metal;

// D65 sRGB. The inputs are straight-alpha PNG pixels.
float3 onBackground(uchar4 p, uint background) {
    return float3((uint3(p.rgb)*uint(p.a) + background*(255u-uint(p.a)) + 127u)/255u);
}

float3 labValue(float3 srgb) {
    float3 s = srgb/255.0f;
    s = select(pow((s + 0.055f)/1.055f, 2.4f), s/12.92f, s <= 0.04045f);
    float3 xyz = float3(dot(s,float3(.4124564,.3575761,.1804375))/.95047f,
                        dot(s,float3(.2126729,.7151522,.0721750)),
                        dot(s,float3(.0193339,.1191920,.9503041))/1.08883f);
    float3 f = select(pow(xyz, 1.0f/3.0f), (24389.0f/27.0f*xyz+16.0f)/116.0f, xyz <= 216.0f/24389.0f);
    return float3(116*f.y-16,500*(f.x-f.y),200*(f.y-f.z));
}

float deltaE(float3 p, float3 q) {
    float c = (length(p.yz)+length(q.yz))*0.5f;
    float v = powr(c/25.0f,7.0f);
    float g = 1.0f+0.5f*(1.0f-sqrt(v/(1.0f+v)));
    p.y *= g;
    q.y *= g;
    float c1=length(p.yz), c2=length(q.yz);
    float h1=c1==0 ? 0 : atan2(p.z,p.y), h2=c2==0 ? 0 : atan2(q.z,q.y);
    if (h1<0) h1+=2*M_PI_F;
    if (h2<0) h2+=2*M_PI_F;
    float dh=h2-h1, h=(h1+h2)*0.5f;
    if (c1*c2==0) { dh=0; h=h1+h2; }
    else if (abs(dh)>M_PI_F) {
        dh+=dh>0 ? -2*M_PI_F : 2*M_PI_F;
        h+=h<M_PI_F ? M_PI_F : -M_PI_F;
    }
    c=(c1+c2)*0.5f;
    float t=1-.17f*cos(h-M_PI_F/6)+.24f*cos(2*h)+.32f*cos(3*h+M_PI_F/30)-.2f*cos(4*h-(63.0f*M_PI_F/180.0f));
    float ll=(p.x+q.x)*0.5f-50.0f;
    ll*=ll;
    float dl=(q.x-p.x)/(1+.015f*ll/sqrt(20+ll));
    float dc=(c2-c1)/(1+.045f*c);
    float dH=2*sqrt(c1*c2)*sin(dh*0.5f)/(1+.015f*c*t);
    v=powr(c/25.0f,7.0f);
    float angle=((h*180.0f/M_PI_F)-275.0f)/25.0f;
    float rt=-2*sqrt(v/(1+v))*sin(M_PI_F/3*exp(-angle*angle));
    return sqrt(max(0.0f,dl*dl+dc*dc+dH*dH+rt*dc*dH));
}

int symmetric(int coord, int length) {
    int k = (coord % (length*2) + length*2) % (length*2);
    return k<length ? k : 2*length-1-k;
}

kernel void measure(device const uchar4 *a [[buffer(0)]], device const uchar4 *b [[buffer(1)]],
                    device const uchar *keep [[buffer(2)]], device float2 *out [[buffer(3)]],
                    constant uint4 &region [[buffer(4)]], constant uint2 &options [[buffer(5)]],
                    uint2 pos [[thread_position_in_grid]]) {
    if (any(pos>=region.zw)) return;
    uint localIndex=pos.y*region.z+pos.x;
    uint index=(region.y+pos.y)*options.x+region.x+pos.x;
    float minSsim=1, maxDE=0;
    for (uint pass=0; pass<options.y; ++pass) {
        uint bg=pass==0 ? 255 : 0;
        if (any(a[index]!=b[index])) {
            maxDE=max(maxDE,deltaE(labValue(onBackground(a[index],bg)),labValue(onBackground(b[index],bg))));
        }
        // Exact integer moments avoid catastrophic cancellation on smooth patches.
        uint3 sx=0,sy=0,sxx=0,syy=0,sxy=0;
        uint n=0;
        for (int dy=-3;dy<=3;++dy) for (int dx=-3;dx<=3;++dx) {
            uint sample=(region.y+symmetric(int(pos.y)+dy,region.w))*options.x+region.x+symmetric(int(pos.x)+dx,region.z);
            if (!keep[sample]) continue;
            uint3 x=uint3(onBackground(a[sample],bg)), y=uint3(onBackground(b[sample],bg));
            sx+=x; sy+=y; sxx+=x*x; syy+=y*y; sxy+=x*y; ++n;
        }
        if (n==0) continue;
        float count2=float(n*n);
        float3 lum=(2*float3(sx*sy)+6.5025f*count2)/(float3(sx*sx+sy*sy)+6.5025f*count2);
        float3 covariance=float3(int3(sxy*n)-int3(sx*sy));
        float3 variance=float3((sxx*n-sx*sx)+(syy*n-sy*sy));
        float3 structure=(2*covariance+58.5225f*count2)/(variance+58.5225f*count2);
        minSsim=min(minSsim,dot(lum*structure,float3(1.0f/3.0f)));
    }
    out[localIndex]=float2(minSsim,maxDE);
}
