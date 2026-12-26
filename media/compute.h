#pragma once
// Shared root signature for capture, local preview and presentation.
// Input coordinates refer to the unpadded source. Encoder padding
// replicates the last visible column/row without changing the aspect.
static const char shader[] = R"hlsl(
cbuffer Params:register(b0){uint w,h,sw,sh,pitch,plane,pattern,colorMode;};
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
float3 area(uint2 p){
#ifdef NATIVE_COLOR
    return src.Load(int3(p,0)).rgb;
#else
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
            float3 c=area(min(p+uint2(x,y),uint2(w-1,h-1)));
            if(mode==2)c=pq(c);
            else if(!synthetic)c=previewSDR(c);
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
        rgb[id.xy]=float4(previewSDR(sum/36.),1);
    }else rgb[id.xy]=float4(previewSDR(area(id.xy)),1);
}
[numthreads(16,16,1)]void display(uint3 id:SV_DispatchThreadID){
    if(id.x>=w||id.y>=h)return;
    float scale=mode ? 65535./256. : 255.;
    float Y=(src.Load(int3(id.xy,0)).r*scale-16.)/219.;
    float2 C=(uv.Load(int3(id.xy/2,0))*scale-128.)/224.;
    float3 c;
    if(mode==2){
        c=scRGB(Y+float3(1.4746*C.y,-.164553*C.x-.571353*C.y,1.8814*C.x));
        linearHDR[id.xy]=float4(c,1.);
        c=previewSDR(c);
    }else{
        c=Y+float3(1.5748*C.y,-.187324*C.x-.468124*C.y,1.8556*C.x);
    }
    rgb[id.xy]=float4(c,1);
}
)hlsl";
struct Compute {
    Graphics cmd;
    ComPtr<ID3D12RootSignature> root;
    ComPtr<ID3D12PipelineState> pipeline;
    ComPtr<ID3D12DescriptorHeap> heap;
    Tex image, hdr;
    UINT w = 0, h = 0;
    D3D12_CPU_DESCRIPTOR_HANDLE slot(UINT n) const {
        auto p = heap->GetCPUDescriptorHandleForHeapStart();
        p.ptr += n * device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
        return p;
    }
    void setup(const char *entry, bool render, const Compute *reuse = nullptr,
               const D3D_SHADER_MACRO *defines = nullptr) {
        cmd.create(render ? D3D12_COMMAND_LIST_TYPE_DIRECT : D3D12_COMMAND_LIST_TYPE_COMPUTE,
                   render ? displayQueue : nullptr, render ? (entry[0] == 'p' ? Preview : Display) : Pack);
        D3D12_DESCRIPTOR_HEAP_DESC hd = {D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 5,
                                         D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE};
        CHECK(device->CreateDescriptorHeap(&hd, IID_PPV_ARGS(&heap)));
        if (reuse) {
            root = reuse->root;
            pipeline = reuse->pipeline;
        } else {
            D3D12_DESCRIPTOR_RANGE ranges[] = {{D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 2, 0, 0, 0},
                                               {D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 3, 0, 0, 2}};
            D3D12_ROOT_PARAMETER params[2] = {};
            params[0].ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE;
            params[0].DescriptorTable = {2, ranges};
            params[1].ParameterType = D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS;
            params[1].Constants = {0, 0, 8};
            D3D12_ROOT_SIGNATURE_DESC rd = {2, params};
            ComPtr<ID3DBlob> sig, code, err;
            CHECK(D3D12SerializeRootSignature(&rd, D3D_ROOT_SIGNATURE_VERSION_1, &sig, &err));
            CHECK(device->CreateRootSignature(0, sig->GetBufferPointer(), sig->GetBufferSize(),
                                              IID_PPV_ARGS(&root)));
            auto hr = D3DCompile(shader, sizeof(shader) - 1, nullptr, defines, nullptr, entry, "cs_5_1",
                                 D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &code, &err);
            if (FAILED(hr) && err)
                fprintf(stderr, "%s\n", (char *)err->GetBufferPointer());
            CHECK(hr);
            D3D12_COMPUTE_PIPELINE_STATE_DESC p = {};
            p.pRootSignature = root.Get();
            p.CS = {code->GetBufferPointer(), code->GetBufferSize()};
            CHECK(device->CreateComputePipelineState(&p, IID_PPV_ARGS(&pipeline)));
        }
        view(nullptr, DXGI_FORMAT_R8G8B8A8_UNORM, 0);
        view(nullptr, DXGI_FORMAT_R8G8_UNORM, 1);
        raw(nullptr, 4);
        target(nullptr);
        target(nullptr, true);
    }
    void view(ID3D12Resource *input, DXGI_FORMAT fmt, UINT plane) {
        D3D12_SHADER_RESOURCE_VIEW_DESC d = {};
        d.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D;
        d.Format = fmt;
        d.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
        d.Texture2D.MipLevels = 1;
        d.Texture2D.PlaneSlice = input ? plane : 0;
        device->CreateShaderResourceView(input, &d, slot(plane));
    }
    void raw(ID3D12Resource *buf, UINT bytes) {
        D3D12_UNORDERED_ACCESS_VIEW_DESC d = {};
        d.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
        d.Format = DXGI_FORMAT_R32_TYPELESS;
        d.Buffer.NumElements = bytes / 4;
        d.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_RAW;
        device->CreateUnorderedAccessView(buf, nullptr, &d, slot(2));
    }
    void target(ID3D12Resource *tex, bool linear = false) {
        D3D12_UNORDERED_ACCESS_VIEW_DESC d = {};
        d.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE2D;
        d.Format = linear ? DXGI_FORMAT_R16G16B16A16_FLOAT : DXGI_FORMAT_R8G8B8A8_UNORM;
        device->CreateUnorderedAccessView(tex, nullptr, &d, slot(linear ? 4 : 3));
    }
    void resize(UINT width, UINT height, bool high = false) {
        if (w == width && h == height && bool(hdr) == high)
            return;
        image = texture(width, height, DXGI_FORMAT_R8G8B8A8_UNORM,
                        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS |
                            D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS);
        target(image.Get());
        hdr = high ? texture(width, height, DXGI_FORMAT_R16G16B16A16_FLOAT,
                             D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)
                   : Tex{};
        target(hdr.Get(), true);
        w = width;
        h = height;
    }
    void dispatch(UINT width, UINT height, UINT sw, UINT sh, UINT pitch = 0, UINT plane = 0,
                  UINT synthetic = 0, UINT mode = 0) {
        ID3D12DescriptorHeap *heaps[] = {heap.Get()};
        auto l = cmd.list.Get();
        l->SetDescriptorHeaps(1, heaps);
        l->SetPipelineState(pipeline.Get());
        l->SetComputeRootSignature(root.Get());
        l->SetComputeRootDescriptorTable(0, heap->GetGPUDescriptorHandleForHeapStart());
        UINT args[] = {width, height, sw, sh, pitch, plane, synthetic, mode};
        l->SetComputeRoot32BitConstants(1, 8, args, 0);
        l->Dispatch(pitch ? (width + 63) / 64 * 2 : (width + 15) / 16, (height + 15) / 16, 1);
    }
};
