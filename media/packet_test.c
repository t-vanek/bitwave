#include <assert.h>
#include <string.h>
#include "libavcodec/avcodec.h"

extern int bw_av1_unit(const AVPacket *, int);

int main(void) {
    // Opaque payload bytes test framing only. The Rust GPU tests additionally
    // validate full AV1 syntax, decoded colors, loss recovery and HDR.
    static const unsigned char sample[] = {0x0a,1,1,0x1a,1,2,0x22,1,3};
    AVPacket *pkt = av_packet_alloc();
    assert(avcodec_find_encoder_by_name("av1_d3d12va") && avcodec_find_decoder_by_name("av1"));
    assert(pkt && av_new_packet(pkt, sizeof(sample) * 2) == 0);
    memcpy(pkt->data, sample, sizeof(sample));
    memcpy(pkt->data + sizeof(sample), sample, sizeof(sample));
    assert(!bw_av1_unit(pkt, 1));
    pkt->size = sizeof(sample);
    assert(bw_av1_unit(pkt, 1) && !bw_av1_unit(pkt, 0));
    for (int i = 0; i < (int)sizeof(sample); ++i) {
        pkt->size = i;
        assert(!bw_av1_unit(pkt, 1));
    }
    pkt->size = sizeof(sample);
    pkt->data[0] |= 0x80;
    assert(!bw_av1_unit(pkt, 1));
    av_packet_free(&pkt);
    return 0;
}
