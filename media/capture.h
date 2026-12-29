#pragma once
#include <memory>
struct Capture : DeviceUser {
    ComPtr<ID3D11Device5> inputDevice;
    ComPtr<ID3D11DeviceContext4> inputContext;
    ComPtr<ID3D11Texture2D> staging;
    ComPtr<ID3D11Fence> sent;
    ComPtr<ID3D12Fence> ready;
    UINT64 tick = 0;
    Tex shared, packed;
    Compute convert, preview;
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT planes[2] = {};
    const UINT color;
    UINT sw = 0, sh = 0, w = 0, h = 0;
    std::shared_ptr<Frame> pool[Depth + 2];
    UINT64 lastUse[Depth + 2] = {}, sequence = 0;
    Point pending() const {
        if (auto p = preview.cmd.pending(); p.value)
            return p;
        return convert.cmd.pending();
    }
    Capture(ID3D11Texture2D *source, UINT width, UINT height, UINT mode = SDR8)
        : color(mode), w(width), h(height) {
        videoFormat(color);
        if (source) {
            D3D11_TEXTURE2D_DESC desc = {};
            source->GetDesc(&desc);
            sw = desc.Width;
            sh = desc.Height;
            VALID(sw && sh && sw <= 16384 && sh <= 16384 && desc.Format == DXGI_FORMAT_R16G16B16A16_FLOAT &&
                  desc.ArraySize == 1 && desc.MipLevels == 1 && desc.SampleDesc.Count == 1);
            ComPtr<ID3D11Device> d;
            source->GetDevice(&d);
            CHECK(d.As(&inputDevice));
            ComPtr<ID3D11DeviceContext> ctx;
            d->GetImmediateContext(&ctx);
            CHECK(ctx.As(&inputContext));
            desc.Usage = D3D11_USAGE_DEFAULT;
            desc.CPUAccessFlags = 0;
            desc.BindFlags = D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET;
            desc.MiscFlags = D3D11_RESOURCE_MISC_SHARED | D3D11_RESOURCE_MISC_SHARED_NTHANDLE;
            CHECK(d->CreateTexture2D(&desc, nullptr, &staging));
            ComPtr<IDXGIResource1> dxgi;
            CHECK(staging.As(&dxgi));
            HANDLE handle = nullptr;
            CHECK(dxgi->CreateSharedHandle(nullptr, DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE,
                                           nullptr, &handle));
            auto hr = device->OpenSharedHandle(handle, IID_PPV_ARGS(&shared));
            CloseHandle(handle);
            CHECK(hr);
            CHECK(device->CreateFence(0, D3D12_FENCE_FLAG_SHARED, IID_PPV_ARGS(&ready)));
            CHECK(device->CreateSharedHandle(ready.Get(), nullptr, GENERIC_ALL, nullptr, &handle));
            hr = inputDevice->OpenSharedFence(handle, IID_PPV_ARGS(&sent));
            CloseHandle(handle);
            CHECK(hr);
        } else {
            sw = w;
            sh = h;
        }
        if (w) {
            VALID(w >= 16 && h >= 16 && w <= sw && h <= sh && w <= 8192 && h <= 8192 && w * h <= 8192 * 4320);
            using media_cs::Kernel;
            auto kernel = Kernel::Pack;
            if (source && sw == w && sh == h)
                kernel = color == HDR10 ? Kernel::NativeHdr : color == SDR10 ? Kernel::Native10 : Kernel::Native8;
            convert.setup(kernel);
            if (source)
                convert.view(shared.Get(), DXGI_FORMAT_R16G16B16A16_FLOAT, 0);
            auto first = next();
            auto desc = first->tex->GetDesc();
            UINT64 total = 0;
            device->GetCopyableFootprints(&desc, 0, 2, 0, planes, nullptr, nullptr, &total);
            VALID(total < UINT32_MAX && planes[1].Footprint.RowPitch == planes[0].Footprint.RowPitch);
            packed = buffer((UINT)total, false, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS);
            convert.raw(packed.Get(), (UINT)total);
        }
    }
    std::shared_ptr<Frame> next() {
        const UINT64 grace = vram::underPressure() ? 24 : 180;
        constexpr UINT count = Depth + 2;
        UINT reusable = count, empty = count;
        ++sequence;
        for (UINT i = 0; i < count; ++i) {
            auto &ptr = pool[i];
            if (!ptr) {
                if (empty == count)
                    empty = i;
            } else if (ptr.use_count() == 1 && Point{ptr->ready.Get(), ptr->point}.complete()) {
                if (reusable == count)
                    reusable = i;
                else if (sequence - lastUse[i] >= grace) {
                    ptr.reset();
                    ++vram::shrinks;
                }
            }
        }
        if (reusable == count) {
            if (empty == count)
                return {};
            reusable = empty;
            pool[reusable] = std::make_shared<Frame>(
                texture((w + 63) & ~63u, (h + 15) & ~15u, videoFormat(color)), w, h);
        }
        lastUse[reusable] = sequence;
        return pool[reusable];
    }
    void submit(ID3D11Texture2D *source) {
        D3D11_TEXTURE2D_DESC desc;
        source->GetDesc(&desc);
        VALID(desc.Width == sw && desc.Height == sh);
        // A single release fence covers both readers of this WGC texture.
        if (tick)
            CHECK(inputContext->Wait(sent.Get(), tick + 1));
        tick = tick ? tick + 2 : 1;
        inputContext->CopyResource(staging.Get(), source);
        CHECK(inputContext->Signal(sent.Get(), tick));
        inputContext->Flush();
    }
    std::shared_ptr<Frame> scale(UINT pattern = 0) {
        auto dst = next();
        if (!dst || !convert.cmd.available()) {
            ++pressure;
            return {};
        }
        auto &c = convert.cmd;
        c.begin();
        if (ready)
            CHECK(c.queue->Wait(ready.Get(), tick));
        constexpr auto common = D3D12_RESOURCE_STATE_COMMON;
        c.transition(packed.Get(), common, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        convert.dispatch(w, h, sw, sh, planes[0].Footprint.RowPitch, (UINT)planes[1].Offset, pattern, color);
        c.transition(packed.Get(), D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        c.transition(dst->tex.Get(), common, D3D12_RESOURCE_STATE_COPY_DEST);
        for (UINT i = 0; i < 2; ++i) {
            D3D12_TEXTURE_COPY_LOCATION src = {packed.Get(), D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT};
            src.PlacedFootprint = planes[i];
            D3D12_TEXTURE_COPY_LOCATION to = {dst->tex.Get(), D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX};
            to.SubresourceIndex = i;
            c.list->CopyTextureRegion(&to, 0, 0, 0, &src, nullptr);
        }
        c.transition(dst->tex.Get(), D3D12_RESOURCE_STATE_COPY_DEST, common);
        c.submit();
        dst->ready = c.fence;
        dst->point = c.tick;

        return dst;
    }
    Tex thumb(UINT tw, UINT th) {
        if (!preview.root) {
            preview.setup(media_cs::Kernel::Preview);
            preview.view(shared.Get(), DXGI_FORMAT_R16G16B16A16_FLOAT, 0);
        }
        if (!preview.cmd.available() || ((preview.w != tw || preview.h != th) && preview.cmd.pending().value))
            return {};
        preview.resize(tw, th);
        auto &c = preview.cmd;
        c.begin();
        CHECK(c.queue->Wait(ready.Get(), tick));
        c.transition(preview.image.Get(), D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        preview.dispatch(tw, th, sw, sh);
        c.transition(preview.image.Get(), D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON);
        c.submit();
        return preview.image;
    }
};

API Capture *oz_capture17(ID3D11Texture2D *source, UINT w, UINT h, UINT color) {
    try {
        return new Capture(source, w, h, color);
    } catch (...) {
        return nullptr;
    }
}
API void oz_drop_capture(Capture *c) { retire(c); }
API void oz_drop_frame(Picture *p) { delete p; }
API Picture *oz_frame18(Capture *c, ID3D11Texture2D *source, UINT tw, UINT th, ID3D12Resource **view,
                        int *busy) {
    try {
        *view = nullptr;
        VALID(!media71::lost.load());
        if (source)
            c->submit(source);
        // A synthetic capture has no preview. Use its otherwise unused width
        // argument for the benchmark's moving pattern. Live WGC always uses 0.
        const UINT pattern = source ? 0u : (tw >= 4 ? tw : 1u);
        auto pic = c->w ? c->scale(pattern) : Picture{};
        Tex thumbnail;
        if (tw && th && source)
            thumbnail = c->thumb(tw, th);
        if (source) {
            auto &q = c->w ? c->convert.cmd : c->preview.cmd;
            // Each submitted reader already waits on this input. Join the
            // preview only when it read this frame. Without either reader the
            // release signal must still follow the D3D11 copy.
            if (c->w && thumbnail)
                q.after(c->preview.cmd);
            if (!pic && !thumbnail)
                CHECK(q.queue->Wait(c->ready.Get(), c->tick));
            CHECK(q.queue->Signal(c->ready.Get(), c->tick + 1));
        }
        // Only publish resources once the release signal has been queued.
        auto frame = pic ? new Picture(std::move(pic)) : nullptr;
        *busy = !frame && (c->w || !thumbnail);
        *view = thumbnail.Detach();
        return frame;
    } catch (...) {
        *busy = 0;
        return nullptr;
    }
}
// Deterministic stress fixture; no desktop or window involved.
API Picture *oz_noise18(UINT mode) {
    try {
        std::unique_ptr<Capture, decltype(&oz_drop_capture)> test(new Capture(nullptr, 3840, 2160, mode),
                                                                  oz_drop_capture);
        return new Picture(test->scale(3));
    } catch (...) {
        return nullptr;
    }
}
API Encoder *oz_encoder17(UINT w, UINT h, UINT fps, UINT qp, UINT color) {
    try {
        return new Encoder((w + 63) & ~63u, (h + 15) & ~15u, fps, qp * 4, color);
    } catch (...) {
        return nullptr;
    }
}
API int oz_reconfigure(Encoder *e, UINT qp) {
    if (!e->canChange || qp < 1 || qp > 51)
        return 0;
    e->quant = {4 * qp, 4 * qp, 4 * qp};
    e->seq.Flags = D3D12_VIDEO_ENCODER_SEQUENCE_CONTROL_FLAG_RATE_CONTROL_CHANGE;
    ++vram::reconfigurations;
    return 1;
}
API void oz_drop_encoder(Encoder *e) { retire(e); }
API int oz_push19(Encoder *e, Picture *frame, int force, UINT growth) {
    try {
        VALID(e && frame && *frame && growth <= 6);
        auto &pic = **frame;
        VALID(e->res.Width == ((pic.w + 63) & ~63u) && e->res.Height == ((pic.h + 15) & ~15u));
        VALID(pic.tex->GetDesc().Format == e->fmt);
        if (!e->tail)
            for (UINT i = 0; i < growth && e->capacity < (64u << 20); ++i)
                e->capacity *= 2;
        return e->push(*frame, force != 0);
    } catch (...) {
        return -1;
    }
}
API int oz_pop19(Encoder *e, const uint8_t **out, int *key) {
    try {
        int n = e->pop(key);
        if (n > 0)
            *out = e->packet.data();
        return n;
    } catch (const Encoder::Oversize &) {
        return -2;
    } catch (...) {
        return -1;
    }
}
API Picture *oz_retain19(Picture *frame) { return new (std::nothrow) Picture(*frame); }
