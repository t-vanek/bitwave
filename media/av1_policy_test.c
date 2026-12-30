// Synthetic capability fixtures, independent of the installed graphics card.
#include <assert.h>
#include <string.h>
#include <stdio.h>
#include "libavcodec/cbs_av1.h"
#include <windows.h>
#include <d3d12.h>
#include <d3d12video.h>
#include "bw_av1_policy.h"
#include <stdlib.h>
#undef assert
#define assert(condition) do { if (!(condition)) { fprintf(stderr, "AV1 test failed at %d: %s\n", __LINE__, #condition); exit(1); } } while (0)

// Write and re-read actual AV1 sequence and frame OBUs with independent
// libavcodec contexts. The fixture contains no screen content or GPU input.
static void check_header(void) {
    CodedBitstreamContext *writer = NULL, *reader = NULL;
    CodedBitstreamFragment src = {0}, parsed = {0};
    AV1RawOBU sequence = {0}, frame = {0};
    AV1RawSequenceHeader *seq = &sequence.obu.sequence_header;
    AV1RawFrameHeader *fh = &frame.obu.frame_header;
    D3D12_VIDEO_ENCODER_AV1_SEGMENTATION_CONFIG s = {0};
    sequence.header.obu_type = AV1_OBU_SEQUENCE_HEADER;
    frame.header.obu_type = AV1_OBU_FRAME_HEADER;
    sequence.header.obu_has_size_field = frame.header.obu_has_size_field = 1;
    seq->frame_width_bits_minus_1 = seq->frame_height_bits_minus_1 = 5;
    seq->max_frame_width_minus_1 = seq->max_frame_height_minus_1 = 63;
    seq->enable_restoration = seq->enable_cdef = 1;
    seq->seq_force_integer_mv = AV1_SELECT_INTEGER_MV;
    seq->color_config.color_description_present_flag = 1;
    seq->color_config.color_primaries = seq->color_config.transfer_characteristics = seq->color_config.matrix_coefficients = 1;
    seq->color_config.subsampling_x = seq->color_config.subsampling_y = 1;
    fh->frame_type = AV1_FRAME_KEY;
    fh->show_frame = fh->error_resilient_mode = fh->uniform_tile_spacing_flag = 1;
    fh->primary_ref_frame = AV1_PRIMARY_REF_NONE;
    fh->refresh_frame_flags = 255;
    fh->frame_width_minus_1 = fh->frame_height_minus_1 = 63;
    fh->render_width_minus_1 = fh->render_height_minus_1 = 63;
    fh->base_q_idx = 96;
    static const int8_t deltas[] = {1, 0, 0, 0, -1, 0, -1, -1};
    memcpy(fh->loop_filter_ref_deltas, deltas, sizeof(deltas));
    fh->tile_cols = fh->tile_rows = 1;
    fh->tx_mode = bw_av1_tx_mode(4, AV1_TX_MODE_LARGEST);
    s.NumSegments = 2;
    s.SegmentsData[1].EnabledFeatures = D3D12_VIDEO_ENCODER_AV1_SEGMENTATION_MODE_FLAG_ALT_Q;
    s.SegmentsData[1].FeatureValue[0] = -12;
    assert(!bw_av1_segments(fh, &s, NULL));
    assert(ff_cbs_init(&writer, AV_CODEC_ID_AV1, NULL) == 0);
    assert(ff_cbs_init(&reader, AV_CODEC_ID_AV1, NULL) == 0);
    assert(ff_cbs_insert_unit_content(&src, -1, AV1_OBU_SEQUENCE_HEADER, &sequence, NULL) == 0);
    assert(ff_cbs_insert_unit_content(&src, -1, AV1_OBU_FRAME_HEADER, &frame, NULL) == 0);
    assert(ff_cbs_write_fragment_data(writer, &src) >= 0);
    assert(ff_cbs_read(reader, &parsed, NULL, src.data, src.data_size) >= 0);
    assert(parsed.nb_units == 2 && parsed.units[1].content);
    AV1RawOBU *obu = parsed.units[1].content;
    fh = &obu->obu.frame_header;
    assert(fh->segmentation_enabled && fh->feature_enabled[1][0]);
    assert(fh->feature_value[1][0] == -12 && fh->tx_mode == AV1_TX_MODE_SELECT);
    ff_cbs_fragment_free(&src);
    ff_cbs_fragment_free(&parsed);
    ff_cbs_close(&writer);
    ff_cbs_close(&reader);
    puts("AV1: FFmpeg CBS sequence + segmented keyframe round trip OK");
}

int main(void) {
    check_header();
    // RTX 5070 Ti, 621.47. The missing 0x10000 and keyframe TX mask
    // are both from the reported failure. Don't enable unrelated flags.
    assert(bw_av1_features(0x11400, 0x11400, 0x1400) == 0x11400);
    assert(bw_av1_tx_mode(4, AV1_TX_MODE_LARGEST) == AV1_TX_MODE_SELECT);
    assert(bw_av1_tx_mode(4, AV1_TX_MODE_SELECT) == AV1_TX_MODE_SELECT);
    // AMD-like optional tools stay optional. Intel-like restricted TX and
    // decode-only fixtures are policy tests, not measured vendor capability lists.
    assert(bw_av1_features(0x11400, 0, 0x1400) == 0x1400);
    assert(bw_av1_tx_mode(6, AV1_TX_MODE_LARGEST) == AV1_TX_MODE_LARGEST);
    assert(bw_av1_features(0x18000, 0x8000, 0) == 0x8000);
    assert(bw_av1_features(0, 0, 0) == 0);
    assert(bw_av1_tx_mode(2, AV1_TX_MODE_SELECT) == AV1_TX_MODE_LARGEST);
    assert(bw_av1_tx_mode(1, AV1_TX_MODE_SELECT) < 0);
    assert(bw_av1_features(0xffffffff, 0x80000000, 0) == 0);
    AV1RawFrameHeader fh = {0};
    D3D12_VIDEO_ENCODER_AV1_SEGMENTATION_CONFIG s = {0};
    fh.primary_ref_frame = AV1_PRIMARY_REF_NONE;
    s.NumSegments = 8;
    s.SegmentsData[7].EnabledFeatures =
        D3D12_VIDEO_ENCODER_AV1_SEGMENTATION_MODE_FLAG_ALT_Q |
        D3D12_VIDEO_ENCODER_AV1_SEGMENTATION_MODE_FLAG_ALT_GLOBALMV;
    s.SegmentsData[7].FeatureValue[0] = -30;
    assert(!bw_av1_segments(&fh, &s, NULL));
    assert(fh.segmentation_enabled && fh.segmentation_update_map && fh.segmentation_update_data);
    assert(!fh.segmentation_temporal_update && fh.feature_enabled[7][0] && fh.feature_enabled[7][7]);
    assert(fh.feature_value[7][0] == -30 && !fh.feature_enabled[7][1]);
    fh.primary_ref_frame = 0;
    s.UpdateMap = s.TemporalUpdate = 1;
    CodedBitstreamAV1Context cbs = {0};
    fh.ref_frame_idx[0] = 3;
    assert(bw_av1_segments(&fh, &s, &cbs) < 0);
    cbs.ref[3].valid = 1;
    cbs.ref[3].feature_enabled[7][0] = 1;
    cbs.ref[3].feature_value[7][0] = -21;
    assert(!bw_av1_segments(&fh, &s, &cbs) && fh.segmentation_temporal_update && !fh.segmentation_update_data);
    assert(fh.feature_enabled[7][0] && fh.feature_value[7][0] == -21);
    s.UpdateData = 1;
    s.SegmentsData[7].FeatureValue[0] = -256;
    assert(bw_av1_segments(&fh, &s, &cbs) < 0);
    s.NumSegments = 9;
    assert(bw_av1_segments(&fh, &s, &cbs) < 0);
    s.NumSegments = 0;
    assert(!bw_av1_segments(&fh, &s, &cbs) && !fh.segmentation_enabled);
    puts("AV1: NVIDIA RTX 5070 Ti, AMD and Intel policy fixtures + segmentation metadata OK");
    return 0;
}
