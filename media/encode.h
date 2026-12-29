using Output = D3D12_VIDEO_ENCODER_OUTPUT_METADATA;
using Tile = D3D12_VIDEO_ENCODER_FRAME_SUBREGION_METADATA;
using Layout = D3D12_VIDEO_ENCODER_AV1_PICTURE_CONTROL_SUBREGIONS_LAYOUT_DATA_TILES;
using Values = D3D12_VIDEO_ENCODER_AV1_POST_ENCODE_VALUES;
struct Oversize {};
static constexpr UINT NetworkPayload = 2500000 - 9;
struct Job {
    Picture frame;
    Tex data, metadata, resolved, cpu, stats;
    UINT capacity = 0, readSize = 0, copied = 0;
    UINT64 lastUse = 0;
    av1_buffers::Capacity readPolicy;
    uint8_t *info = nullptr, *bytes = nullptr;
    D3D12_VIDEO_ENCODER_AV1_PICTURE_CONTROL_CODEC_DATA pic = {};
    bool key = false;
    Point end;
    void resizeReadback(UINT n) {
        if (readSize == n)
            return;
        auto next = buffer(n, true);
        auto ptr = mapped(next.Get());
        if (n < readSize)
            ++vram::shrinks;
        cpu = std::move(next);
        bytes = ptr;
        readSize = n;
    }
    void prepare(UINT size, UINT meta) {
        if (!stats) {
            metadata = buffer(meta);
            resolved = buffer(16384);
            stats = buffer(16384, true);
            info = mapped(stats.Get());
        }
        if (size > capacity) {
            data = buffer(size);
            capacity = size;
        }
    }
} jobs[Depth];
UINT capacity = 0, metaSize = 0;
av1_buffers::Forecast forecast;
UINT64 head = 0, tail = 0;
Commands<ID3D12VideoEncodeCommandList2> cmd;
Graphics copy;
Tex refs[2];
Point pending() const {
    if (auto p = copy.pending(); p.value)
        return p;
    return cmd.pending();
}
UINT sub[2] = {}, index = 0, step = 0;
bool array = false, canChange = false;
Bytes packet;
void allocate(D3D12_VIDEO_ENCODER_SUPPORT_FLAGS flags) {
    D3D12_FEATURE_DATA_VIDEO_ENCODER_RESOURCE_REQUIREMENTS req = {};
    req.Codec = codec;
    req.Profile = profile;
    req.InputFormat = fmt;
    req.PictureTargetResolution = res;
    CHECK(vd->CheckFeatureSupport(D3D12_FEATURE_VIDEO_ENCODER_RESOURCE_REQUIREMENTS, &req, sizeof req));
    VALID(req.IsSupported);
    canChange = flags & D3D12_VIDEO_ENCODER_SUPPORT_FLAG_RATE_CONTROL_RECONFIGURATION_AVAILABLE;
    array = (flags & D3D12_VIDEO_ENCODER_SUPPORT_FLAG_RECONSTRUCTED_FRAMES_REQUIRE_TEXTURE_ARRAYS) != 0;
    auto rf = D3D12_RESOURCE_FLAG_VIDEO_ENCODE_REFERENCE_ONLY | D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE;
    refs[0] = texture(res.Width, res.Height, fmt, rf, array ? 2 : 1);
    refs[1] = array ? refs[0] : texture(res.Width, res.Height, fmt, rf);
    sub[1] = array ? 1 : 0;
    cmd.create(D3D12_COMMAND_LIST_TYPE_VIDEO_ENCODE);
    copy.create(D3D12_COMMAND_LIST_TYPE_COPY, nullptr, Readback);
    // Allow high-entropy pictures to complete before deciding to requantize.
    // Allocate for coded area and bit depth, grow on driver overflow.
    capacity =
        std::clamp<UINT>(std::bit_ceil(res.Width * res.Height * (color ? 2u : 1u)), 1u << 20, 64u << 20);
    metaSize = std::max(req.MaxEncoderOutputMetadataBufferSize, 16384U);
}
void barrier(UINT slot, D3D12_RESOURCE_STATES before, D3D12_RESOURCE_STATES after) {
    if (!array)
        cmd.transition(refs[slot].Get(), before, after);
    else
        for (UINT plane = 0; plane < 2; plane++)
            cmd.transition(refs[slot].Get(), before, after, slot + 2 * plane);
}
bool push(const Picture &inputFrame, bool force) {
    VALID(!media71::lost.load());
    if (tail - head == Depth || !cmd.available() || !copy.available()) {
        ++pressure;
        return false;
    }
    const bool tight = vram::underPressure();
    auto &j = jobs[tail % Depth];
    // [head,tail) owns the submitted jobs. Only pop() can advance head,
    // after the final copy fence has completed and the packet is packed.
    // Prefer the hottest free slot. E.g. a one-frame pipeline needs just one
    // bitstream buffer even though the submission ring can handle four.
    for (UINT64 i = tail + 1; i < head + Depth; ++i) {
        auto &idle = jobs[i % Depth];
        if (idle.lastUse > j.lastUse)
            std::swap(idle, j);
        if (idle.lastUse && tail - idle.lastUse >= (tight ? 12u : 180u)) {
            idle = Job{};
            ++vram::shrinks;
        }
    }
    j.prepare(capacity, metaSize);
    j.frame = inputFrame;
    auto input = inputFrame->tex.Get();
    if (inputFrame->point)
        CHECK(cmd.queue->Wait(inputFrame->ready.Get(), inputFrame->point));
    auto &data = j.data, &metadata = j.metadata, &resolved = j.resolved;
    const bool key = force || step >= gop.IntraDistance || step == 0;
    if (key)
        step = 0;
    j.key = key;
    j.copied = std::min({capacity, NetworkPayload, forecast.bytes[key]});
    j.resizeReadback(j.readPolicy.target(j.readSize, j.copied, tight));
    auto &pic = j.pic;
    pic = {};
    pic.FrameType = (D3D12_VIDEO_ENCODER_AV1_FRAME_TYPE)(key ? 0 : 1);
    pic.InterpolationFilter = D3D12_VIDEO_ENCODER_AV1_INTERPOLATION_FILTERS_SWITCHABLE;
    pic.TxMode = tx[key ? 0 : 1];
    pic.OrderHint = order ? step : 0;
    pic.SuperResDenominator = 8;
    pic.PictureIndex = step;
    pic.PrimaryRefFrame = key ? 7 : 0;
    pic.RefreshFrameFlags = key ? 255 : 1;
    pic.Quantization.BaseQIndex = quant.ConstantQP_FullIntracodedFrame;
    if (key)
        pic.Flags = D3D12_VIDEO_ENCODER_AV1_PICTURE_CONTROL_FLAG_ENABLE_ERROR_RESILIENT_MODE;
    for (auto &d : pic.ReferenceFramesReconPictureDescriptors)
        d.ReconstructedPictureResourceIndex = 0xff;
    D3D12_VIDEO_ENCODER_ENCODEFRAME_INPUT_ARGUMENTS args = {};
    args.SequenceControlDesc = seq;
    args.pInputFrame = input;
    auto &control = args.PictureControlDesc;
    control.Flags = D3D12_VIDEO_ENCODER_PICTURE_CONTROL_FLAG_USED_AS_REFERENCE_PICTURE;
    control.PictureControlCodecData.DataSize = sizeof(pic);
    control.PictureControlCodecData.pAV1PicData = &pic;
    const UINT last = index ^ 1;
    ID3D12Resource *ref = refs[last].Get();
    if (!key) {
        control.ReferenceFrames = {1, &ref, &sub[last]};
        auto &d = pic.ReferenceFramesReconPictureDescriptors[0];
        d.ReconstructedPictureResourceIndex = 0;
        d.PictureIndex = step - 1;
        d.OrderHint = order ? step - 1 : 0;
        d.FrameType = (D3D12_VIDEO_ENCODER_AV1_FRAME_TYPE)(step == 1 ? 0 : 1);
    }
    D3D12_VIDEO_ENCODER_ENCODEFRAME_OUTPUT_ARGUMENTS out = {};
    out.Bitstream = {data.Get(), 0};
    out.ReconstructedPicture = {refs[index].Get(), sub[index]};
    out.EncoderOutputMetadata = {metadata.Get(), 0};
    D3D12_VIDEO_ENCODER_RESOLVE_METADATA_INPUT_ARGUMENTS ri = {};
    ri.EncoderCodec = codec;
    ri.EncoderProfile = profile;
    ri.EncoderInputFormat = fmt;
    ri.EncodedPictureEffectiveResolution = res;
    ri.HWLayoutMetadata = out.EncoderOutputMetadata;
    D3D12_VIDEO_ENCODER_RESOLVE_METADATA_OUTPUT_ARGUMENTS ro = {{resolved.Get(), 0}};
    constexpr auto common = D3D12_RESOURCE_STATE_COMMON, rd = D3D12_RESOURCE_STATE_VIDEO_ENCODE_READ,
                   wr = D3D12_RESOURCE_STATE_VIDEO_ENCODE_WRITE;
    cmd.begin();
    cmd.transition(input, common, rd);
    barrier(index, common, wr);
    if (!key)
        barrier(last, common, rd);
    cmd.transition(data.Get(), common, wr);
    cmd.transition(metadata.Get(), common, wr);
    cmd.list->EncodeFrame(encoder.Get(), heap.Get(), &args, &out);
    cmd.transition(metadata.Get(), wr, rd);
    cmd.transition(resolved.Get(), common, wr);
    cmd.list->ResolveEncoderOutputMetadata(&ri, &ro);
    cmd.transition(resolved.Get(), wr, common);
    cmd.transition(metadata.Get(), rd, common);
    cmd.transition(data.Get(), wr, common);
    cmd.transition(input, rd, common);
    barrier(index, wr, common);
    if (!key)
        barrier(last, rd, common);
    cmd.submit();
    copy.after(cmd);
    copy.begin();
    copy.list->CopyResource(j.stats.Get(), resolved.Get());
    copy.list->CopyBufferRegion(j.cpu.Get(), 0, data.Get(), 0, j.copied);
    copy.submit();
    j.end = copy.point();
    j.lastUse = ++tail;
    if (tight)
        ++vram::tightFrames;
    seq.Flags = {};
    index ^= 1;
    ++step;
    return true;
}
int pop(int *isKey) {
    VALID(head < tail);
    auto &j = jobs[head % Depth];
    if (!j.end.complete())
        return 0;
    VALID(j.end.fence->GetCompletedValue() != UINT64_MAX);
    const auto &pic = j.pic;
    bool key = j.key;
    auto m = (const Output *)j.info;
    auto tile = (const Tile *)(m + 1);
    auto count = tiles.RowCount * tiles.ColCount;
    if (m->EncodedBitstreamWrittenBytesCount > capacity)
        throw Oversize{};
    if (m->EncodedBitstreamWrittenBytesCount > NetworkPayload)
        throw Oversize{};
    VALID(!m->EncodeErrorFlags && m->WrittenSubregionsCount == count && count > 0 && count <= 8);
    auto layout = (const Layout *)(tile + count);
    auto vals = (const Values *)(layout + 1);
#ifdef PROBE
    fprintf(stderr,
            "stats errors=%llu n=%llu bytes=%llu tile %llu %llu %llu rows=%llu cols=%llu qp=%llu "
            "lf=%llu/%llu delta=%llu seg=%llu prim=%llu\n",
            m->EncodeErrorFlags, m->WrittenSubregionsCount, m->EncodedBitstreamWrittenBytesCount,
            tile->bStartOffset, tile->bSize, tile->bHeaderSize, layout->RowCount, layout->ColCount,
            vals->Quantization.BaseQIndex, vals->LoopFilter.LoopFilterLevel[0],
            vals->LoopFilter.LoopFilterLevel[1], vals->QuantizationDelta.DeltaQPresent,
            vals->SegmentationConfig.NumSegments, vals->PrimaryRefFrame);
#endif
    size_t length = 0;
    for (UINT i = 0; i < count; i++) {
        if (!tile[i].bSize || tile[i].bSize > capacity - length)
            throw Oversize{};
        if (tile[i].bSize > NetworkPayload - length)
            throw Oversize{};
        VALID(tile[i].bSize > tile[i].bStartOffset);
        length += tile[i].bSize;
    }
    if (length > j.copied) {
        // The first readback has finished. Copy only the missing suffix if the
        // committed buffer still fits, otherwise populate a new buffer in full.
        const UINT offset = j.readSize >= length ? j.copied : 0;
        if (!offset) {
            j.resizeReadback(std::bit_ceil(UINT(length)));
            j.readPolicy.quiet = 0;
        }
        copy.begin();
        copy.list->CopyBufferRegion(j.cpu.Get(), offset, j.data.Get(), offset, length - offset);
        copy.submit();
        ++vram::extraCopies;
        j.end = copy.point();
        j.copied = UINT(length);
        return 0;
    }
    forecast.observe(key, UINT(length));
    if (count == 1)
        pack(pic, *vals, j.bytes + tile->bStartOffset, length - tile->bStartOffset, key, 0);
    else {
        VALID(layout->ColCount == tiles.ColCount && layout->RowCount == tiles.RowCount);
        Bytes group = {0}; // one tile group with every tile in raster order
        size_t offset = 0;
        for (UINT i = 0; i < count; i++) {
            const auto size = tile[i].bSize - tile[i].bStartOffset;
            if (i + 1 < count)
                for (int j = 0; j < 4; j++)
                    group.push_back((uint8_t)((size - 1) >> (j * 8)));
            group.insert(group.end(), j.bytes + offset + tile[i].bStartOffset,
                         j.bytes + offset + tile[i].bSize);
            offset += tile[i].bSize;
        }
        pack(pic, *vals, group.data(), group.size(), key, (UINT)layout->ContextUpdateTileId);
    }
    if (packet.size() > NetworkPayload)
        throw Oversize{};
    *isKey = key;
    j.frame.reset();
    ++head;
    return int(packet.size());
}
#include "obu.h"
