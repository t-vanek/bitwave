// The pinned libavcodec owns all AV1 syntax. Enforce only BitWave's transport
// contract here: one complete, single-layer picture with bounded OBU count.
#include "config.h"
#include "libavcodec/packet.h"
#include "libavcodec/av1_parse.h"

int bw_av1_unit(const AVPacket *pkt, int key) {
    int pos = 0, count = 0, sequence = 0, header = 0, tiles = 0, frame = 0;
    while (pos < pkt->size && ++count <= 32) {
        AV1OBU unit;
        int n = ff_av1_extract_obu(&unit, pkt->data + pos, pkt->size - pos, NULL);
        if (n <= 0 || unit.spatial_id || unit.temporal_id)
            return 0;
        switch (unit.type) {
        case AV1_OBU_TEMPORAL_DELIMITER:
            if (pos || unit.size) return 0;
            break;
        case AV1_OBU_SEQUENCE_HEADER:
            if (sequence++ || header || frame || !unit.size) return 0;
            break;
        case AV1_OBU_FRAME:
            if (header || frame++ || !unit.size) return 0;
            break;
        case AV1_OBU_FRAME_HEADER:
            if (header++ || frame || !unit.size) return 0;
            break;
        case AV1_OBU_TILE_GROUP:
            if (!header || !unit.size) return 0;
            ++tiles;
            break;
        default: return 0;
        }
        pos += n;
    }
    return pos == pkt->size && sequence == !!key && (frame || (header && tiles));
}
