#pragma once

namespace media_cs {
enum class Kernel : unsigned { Pack, Native8, Native10, NativeHdr, Preview, Display, Count };
static constexpr unsigned count = static_cast<unsigned>(Kernel::Count);
#ifdef BITWAVE_EMBEDDED_CS
#include <bitwave_compute.generated.h>
static_assert(sizeof(bytecode) / sizeof(bytecode[0]) == count);
#else
// Shared root signature for capture, local preview and presentation.
// Input coordinates refer to the unpadded source. Encoder padding
// replicates the last visible column/row without changing the aspect.
static const char shader[] = R"hlsl(
cbuffer Params:register(b0){uint w,h,sw,sh,pitch,plane,pattern,colorMode,effect;};
// Capture owns its pipeline for exactly one source size, output size and color.
// Compile out the resampler and the unused color paths at native resolution.
#ifdef NATIVE_COLOR
static const uint mode=NATIVE_COLOR,synthetic=0;
#else
#define mode colorMode
#define synthetic pattern
#endif
Texture2D<float4> src:register(t0);
Texture2D<float2> uv:register(t1);
RWByteAddressBuffer nv:register(u0);
RWTexture2D<unorm float4> rgb:register(u1);
float3 grade(float3 c){
    float y=dot(c,float3(.2126,.7152,.0722));
    if(effect==1)return y.xxx;
    if(effect==2)return max(0.,lerp(y.xxx,c,1.30)*1.08-.008);
    if(effect==3)return c*float3(1.08,1.,.80);
    return c;
}
float3 area(uint2 p){
#ifdef NATIVE_COLOR
    return src.Load(int3(p,0)).rgb;
#else
    // Benchmark scene 1 scrolls the entire image. Use integer phases so
    // long runs remain reproducible and motion stays smooth across wraps.
    if((synthetic>>28u)==3u){
        // Scroll a selected local image 1:1, preserving fine strokes.
        uint t=synthetic&0x0fffffffu;
        uint2 pos=(p+uint2(3u*t,t))%uint2(sw,sh);
        float3 c=src.Load(int3(pos,0)).rgb;
        if(mode!=2)return c;
        return lerp(c/12.92,pow((c+.055)/1.055,2.4),step(.04045,c));
    }
    if((synthetic>>28u)==1u){
        uint frameId=synthetic&0x0fffffffu;
        uint x=p.x+frameId*21u, y=p.y+frameId*11u;
        float3 t=float3(x&511u,y&255u,(x+y)&511u)/float3(512.,256.,512.);
        float3 base=.05+.85*abs(2.*t-1.);
        float light=(((x/96u)^(y/64u))&1u)?1.:.55;
        return base*light*(mode==2?7.5:1.);
    }
    if(synthetic>=4u){
        // Switch benchmark only. Repeated 5x7 AV1 glyphs use one- and
        // two-pixel strokes to expose damage to fine text during adaptation.
        uint frameId=(synthetic&0x0fffffffu)-4u;
        if((synthetic>>28u)==2u && p.y>=h-64u){
            uint scale=(p.y>=h-32u)?2u:1u;
            uint gx=(p.x/scale)%8u, gy=((p.y-(h-64u))/scale)%8u;
            uint glyph=(p.x/(8u*scale))%3u;
            uint a=gy==0u?14u:(gy==3u?31u:17u);
            uint v=gy<4u?17u:(gy<6u?10u:4u);
            uint one=gy==1u?6u:(gy==6u?14u:4u);
            uint row=glyph==0u?a:(glyph==1u?v:one);
            float value=(gy<7u && ((row>>gx)&1u)!=0u)?.94:.015;
            return float3(value,value,value);
        }
        float2 position=float2(p)/float2(w,h);
        float3 backdrop=float3(.05+.35*position.x,.12+.50*position.y,.66-.30*position.x);
        uint x=(p.x+w-(frameId*13u)%w)%w;
        uint y=(p.y+h-(frameId*5u)%h)%h;
        if(x<w/4u && y<h/3u){
            float3 stripe=((x/16u+y/32u)&1u)?float3(.98,.44,.03):float3(.08,.92,.76);
            return stripe*(mode==2?7.5:1.);
        }
        return backdrop;
    }
    if(synthetic==3){
        uint v=(p.y*w+p.x)*747796405u+2891336453u;
        uint b=((v >> ((v >> 28u) + 4u)) ^ v)*277803737u;
        b=(b>>22u)^b;
        return float3(b&255,(b>>8)&255,(b>>16)&255)/255.;
    }
    if(synthetic && mode==2 && p.x<64)return float3(12.5,12.5,12.5);
    if(synthetic)return float3(((p.x/64+p.y/64+synthetic-1)%2)==0?120:230,(p.y/5)%256,(p.x/8)%256)/255.;
    uint2 a=uint2(sw,sh),b=uint2(w,h);
    if(all(a==b))return src.Load(int3(p,0)).rgb;
    uint2 lo=p*a,hi=lo+a;float3 sum=0;
    for(uint y=lo.y/b.y;y<(hi.y+b.y-1)/b.y;++y){
        uint wy=min(hi.y,(y+1)*b.y)-max(lo.y,y*b.y);
        for(uint x=lo.x/b.x;x<(hi.x+b.x-1)/b.x;++x){
            uint wx=min(hi.x,(x+1)*b.x)-max(lo.x,x*b.x);
            sum+=src.Load(int3(x,y,0)).rgb*float(wx*wy);
        }
    }
    return sum/float(a.x*a.y);
#endif
}
// WGC scRGB uses linear BT.709 primaries, 1.0 = 80 cd/m^2.
RWTexture2D<float4> linearHDR:register(u2);
float3 sRGB(float3 c){
    c=saturate(c);
    return lerp(12.92*c,1.055*pow(c,1./2.4)-.055,step(.0031308,c));
}
float3 previewSDR(float3 c){
    c=max(c,0.);
    float peak=max(max(c.x,c.y),c.z);
    // Preserve darks, roll highlights off smoothly without clipping each channel.
    if(peak>.75)c*=(1.-.25/(1.+4.*(peak-.75)))/peak;
    return sRGB(c);
}
float3 pq(float3 c){
    float3 wide=mul(float3x3(.627404,.329283,.043313,
                             .069097,.919540,.011363,
                             .016391,.088013,.895596),c);
    float3 m=pow(saturate(wide/125.),2610./16384.);
    return pow((.8359375+18.8515625*m)/(1.+18.6875*m),2523./32.);
}
float3 scRGB(float3 c){
    float3 m=pow(saturate(c),32./2523.);
    float3 wide=125.*pow(max(m-.8359375,0.)/(18.8515625-18.6875*m),16384./2610.);
    return mul(float3x3(1.660491,-.587641,-.072850,
                        -.12455,1.1329,-.00835,
                        -.018151,-.100579,1.11873),wide);
}
float luma(float3 c){return dot(c,mode==2?float3(.2627,.678,.0593):float3(.2126,.7152,.0722));}
[numthreads(8,8,1)]void pack(uint3 id:SV_DispatchThreadID){
    uint2 p=id.xy*uint2(4,2);
    if(p.x>=((w+63)&~63u)||p.y>=((h+15)&~15u))return;
    uint yy[2]={0,0},chroma=0;
    [unroll]for(uint pair=0;pair<2;pair++){
        float3 avg=0;
        uint hi[2]={0,0};
        [unroll]for(uint j=0;j<4;j++){
            uint x=pair*2+(j%2),y=j/2;
            float3 c=grade(area(min(p+uint2(x,y),uint2(w-1,h-1))));
            if(mode==2)c=pq(c);
            else if(!synthetic)c=previewSDR(c);
            else c=saturate(c);
            avg+=.25*c;
            float Y=luma(c);
            if(mode) hi[y]|=uint(round(64.+876.*Y))<<((j%2)*16+6);
            else yy[y]|=uint(round(16.+219.*Y))<<(x*8);
        }
        float l=luma(avg);
        float2 diff=(avg.br-l)/(mode==2?float2(.9407,.7373):float2(.9278,.7874));
        if(mode){
            uint2 code=uint2(round(512.+448.*diff));
            uint col=p.x*2+pair*4;
            nv.Store(p.y*pitch+col,hi[0]);
            nv.Store((p.y+1)*pitch+col,hi[1]);
            nv.Store(plane+(p.y/2)*pitch+col,(code.x<<6)|(code.y<<22));
        }else{
            uint2 code=uint2(round(128.+112.*diff));
            chroma|=(code.x|(code.y<<8))<<(pair*16);
        }
    }
    if(!mode){
        nv.Store(p.y*pitch+p.x,yy[0]);nv.Store((p.y+1)*pitch+p.x,yy[1]);
        nv.Store(plane+(p.y/2)*pitch+p.x,chroma);
    }
}
[numthreads(16,16,1)]void preview(uint3 id:SV_DispatchThreadID){
    if(id.x>=w||id.y>=h)return;
    // A UHD -> 640x360 thumbnail covers exactly 6x6 pixels per sample.
    // Avoid integer divisions and fractional coverage math for this common case.
    if(sw==6*w && sh==6*h){
        float3 sum=0;
        [unroll]for(uint y=0;y<6;++y)
            [unroll]for(uint x=0;x<6;++x)
                sum+=src.Load(int3(id.xy*6+uint2(x,y),0)).rgb;
        rgb[id.xy]=float4(previewSDR(grade(sum/36.)),1);
    }else rgb[id.xy]=float4(previewSDR(grade(area(id.xy))),1);
}
[numthreads(16,16,1)]void display(uint3 id:SV_DispatchThreadID){
    if(id.x>=w||id.y>=h)return;
    float scale=mode ? 65535./256. : 255.;
    float Y=(src.Load(int3(id.xy,0)).r*scale-16.)/219.;
    float2 C=(uv.Load(int3(id.xy/2,0))*scale-128.)/224.;
    float3 c;
    if(mode==2){
        c=scRGB(Y+float3(1.4746*C.y,-.164553*C.x-.571353*C.y,1.8814*C.x));
        // The display kernel uses plane to request a second, linear output.
        if(plane!=0u)linearHDR[id.xy]=float4(c,1.);
        c=previewSDR(c);
    }else{
        c=Y+float3(1.5748*C.y,-.187324*C.x-.468124*C.y,1.8556*C.x);
    }
    rgb[id.xy]=float4(c,1);
}
)hlsl";

static HRESULT compile(Kernel kernel, ID3DBlob **code, ID3DBlob **errors) {
    struct Variant {
        const char *entry, *native;
    };
    static constexpr Variant variants[] = {
        {"pack", nullptr}, {"pack", "0"}, {"pack", "1"}, {"pack", "2"},
        {"preview", nullptr}, {"display", nullptr},
    };
    static_assert(sizeof(variants) / sizeof(variants[0]) == count);
    auto variant = variants[static_cast<unsigned>(kernel)];
    const D3D_SHADER_MACRO defines[] = {{"NATIVE_COLOR", variant.native}, {nullptr, nullptr}};
    return D3DCompile(shader, sizeof(shader) - 1, nullptr, variant.native ? defines : nullptr,
                      nullptr, variant.entry, "cs_5_1", D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, code, errors);
}
#endif
} // namespace media_cs
