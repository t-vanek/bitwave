// SPDX-License-Identifier: LGPL-2.1-or-later
// BitWave 0.96.3: D3D12 AV1 policy and conversion of resolved driver metadata.
// Included by the patched libavcodec and by the standalone regression test.
#pragma once

static unsigned bw_av1_features(unsigned supported, unsigned required, unsigned selected)
{
    // Only opt into features that have corresponding picture/header handling.
    const unsigned implemented = D3D12_VIDEO_ENCODER_AV1_FEATURE_FLAG_AUTO_SEGMENTATION |
                                 D3D12_VIDEO_ENCODER_AV1_FEATURE_FLAG_ORDER_HINT_TOOLS |
                                 D3D12_VIDEO_ENCODER_AV1_FEATURE_FLAG_CDEF_FILTERING |
                                 D3D12_VIDEO_ENCODER_AV1_FEATURE_FLAG_LOOP_RESTORATION_FILTER;
    return selected | (required & supported & implemented);
}

static int bw_av1_tx_mode(unsigned mask, int preferred)
{
    if (!mask || (mask & (1u << preferred)))
        return preferred;
    if (mask & D3D12_VIDEO_ENCODER_AV1_TX_MODE_FLAG_SELECT)
        return AV1_TX_MODE_SELECT;
    if (mask & D3D12_VIDEO_ENCODER_AV1_TX_MODE_FLAG_LARGEST)
        return AV1_TX_MODE_LARGEST;
    return -1; // ONLY4x4 is for lossless frames, not this CQP configuration.
}

static int bw_av1_segments(AV1RawFrameHeader *fh,
                           const D3D12_VIDEO_ENCODER_AV1_SEGMENTATION_CONFIG *s,
                           const CodedBitstreamAV1Context *cbs)
{
    static const int limit[8] = {255, 63, 63, 63, 63, 7, 0, 0};
    const int independent = fh->primary_ref_frame == AV1_PRIMARY_REF_NONE;
    if (s->NumSegments > AV1_MAX_SEGMENTS || fh->primary_ref_frame > AV1_PRIMARY_REF_NONE)
        return -1;

    fh->segmentation_enabled = s->NumSegments != 0;
    fh->segmentation_update_map = fh->segmentation_enabled && (independent || s->UpdateMap);
    fh->segmentation_temporal_update = !independent && fh->segmentation_update_map && s->TemporalUpdate;
    fh->segmentation_update_data = fh->segmentation_enabled && (independent || s->UpdateData);
    memset(fh->feature_enabled, 0, sizeof(fh->feature_enabled));
    memset(fh->feature_value, 0, sizeof(fh->feature_value));
    if (!fh->segmentation_enabled)
        return 0;
    // CBS validates inferred fields, so inherited values must be materialized
    // even though they have no payload in this frame header.
    if (!fh->segmentation_update_data) {
        const unsigned slot = fh->ref_frame_idx[fh->primary_ref_frame];
        if (!cbs || slot >= AV1_NUM_REF_FRAMES || !cbs->ref[slot].valid)
            return -1;
        memcpy(fh->feature_enabled, cbs->ref[slot].feature_enabled, sizeof(fh->feature_enabled));
        memcpy(fh->feature_value, cbs->ref[slot].feature_value, sizeof(fh->feature_value));
        return 0;
    }
    for (unsigned i = 0; i < s->NumSegments; ++i) {
        const D3D12_VIDEO_ENCODER_AV1_SEGMENT_DATA *seg = &s->SegmentsData[i];
        if (seg->EnabledFeatures & ~UINT64_C(0x1ff))
            return -1;
        for (unsigned j = 0; j < AV1_SEG_LVL_MAX; ++j) {
            // D3D12 mode 0 means disabled. FeatureValue and AV1 start at 0.
            if (!(seg->EnabledFeatures & (UINT64_C(1) << (j + 1))))
                continue;
            const int64_t v = j < 6 ? seg->FeatureValue[j] : 0;
            if (v > limit[j] || v < (j < 5 ? -limit[j] : 0))
                return -1;
            fh->feature_enabled[i][j] = 1;
            fh->feature_value[i][j] = (int16_t)v;
        }
    }
    return 0;
}
