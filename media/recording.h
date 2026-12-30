#pragma once
extern "C" {
#include <libavformat/avformat.h>
#include <libavcodec/bsf.h>
}
#include <cerrno>

// The caller owns a newly created local file. No FFmpeg protocols or URLs.
namespace recording {
constexpr AVRational micros{1,1000000}, samples{1,48000};
struct Writer {
    HANDLE file;
    AVFormatContext *out=nullptr;
    AVIOContext *io=nullptr;
    AVStream *video=nullptr, *audio=nullptr;
    ff::Codec aac;
    ff::Image pcm;
    int filled=0;
    int64_t cursor=0,lastVideo=-1;
    explicit Writer(HANDLE h):file(h){}
    ~Writer() {
        avformat_free_context(out);
        if (io) av_freep(&io->buffer);
        avio_context_free(&io);
    }
    static int write(void *opaque,const uint8_t *p,int n) {
        DWORD done=0;
        return WriteFile(static_cast<Writer *>(opaque)->file,p,n,&done,nullptr) && done==(DWORD)n ?
            n : AVERROR(EIO);
    }
    static int64_t seek(void *opaque,int64_t delta,int whence) {
        auto file=static_cast<Writer *>(opaque)->file;
        LARGE_INTEGER pos{},offset{};
        offset.QuadPart=delta;
        whence&=~AVSEEK_FORCE;
        if (whence==AVSEEK_SIZE) return GetFileSizeEx(file,&pos) ? pos.QuadPart : AVERROR(EIO);
        if (whence<0 || whence>2 || !SetFilePointerEx(file,offset,&pos,whence)) return AVERROR(EIO);
        return pos.QuadPart;
    }
    static ff::Packet packet(const uint8_t *data,int n) {
        VALID(data && n>0 && n<=2500000);
        ff::Packet p(av_packet_alloc());
        VALID(p);
        ff::check(av_new_packet(p.get(),n));
        memcpy(p->data,data,n);
        return p;
    }
    void headers(const uint8_t *data,int n) {
        AVBSFContext *raw=nullptr;
        auto filter=av_bsf_get_by_name("extract_extradata");
        VALID(filter);
        ff::check(av_bsf_alloc(filter,&raw));
        std::unique_ptr<AVBSFContext,ff::Dispose<AVBSFContext,av_bsf_free>> bsf(raw);
        auto par=video->codecpar;
        ff::check(avcodec_parameters_copy(raw->par_in,par));
        raw->time_base_in=micros;
        ff::check(av_bsf_init(raw));
        auto p=packet(data,n);
        p->flags=AV_PKT_FLAG_KEY;
        ff::check(av_bsf_send_packet(raw,p.get()));
        ff::check(av_bsf_receive_packet(raw,p.get()));
        size_t size=0;
        auto extra=av_packet_get_side_data(p.get(),AV_PKT_DATA_NEW_EXTRADATA,&size);
        VALID(extra && size && size<=(size_t)n+256);
        par->extradata=(uint8_t*)av_mallocz(size+AV_INPUT_BUFFER_PADDING_SIZE);
        VALID(par->extradata);
        memcpy(par->extradata,extra,size);
        par->extradata_size=(int)size;
    }
    void init(UINT mp4,UINT kind,UINT color,UINT w,UINT h,UINT fps,UINT sound,const uint8_t *data,int n) {
        VALID(ff::supports(kind,color) && w>=16 && h>=16 && w<=8192 && h<=8192 && fps && fps<=60);
        VALID(!mp4 || kind!=vp::VP8);
        ff::check(avformat_alloc_output_context2(&out,nullptr,mp4?"mp4":"matroska",nullptr));
        auto buf=(uint8_t*)av_malloc(65536);
        VALID(buf);
        io=avio_alloc_context(buf,65536,1,this,nullptr,write,seek);
        if (!io) { av_free(buf); throw std::bad_alloc(); }
        out->pb=io;
        out->flags|=AVFMT_FLAG_CUSTOM_IO;
        out->max_interleave_delta=500000;
        video=avformat_new_stream(out,nullptr);
        VALID(video);
        video->time_base=micros;
        video->avg_frame_rate={(int)fps,1};
        static constexpr AVCodecID ids[]={AV_CODEC_ID_AV1,AV_CODEC_ID_H264,AV_CODEC_ID_HEVC,AV_CODEC_ID_VP8,AV_CODEC_ID_VP9};
        auto par=video->codecpar;
        par->codec_type=AVMEDIA_TYPE_VIDEO;
        par->codec_id=ids[kind];
        par->width=(w+63)&~63u;
        par->height=(h+15)&~15u;
        par->format=color==SDR8 ? AV_PIX_FMT_YUV420P : AV_PIX_FMT_YUV420P10LE;
        par->color_range=AVCOL_RANGE_MPEG;
        par->color_primaries=color==HDR10 ? AVCOL_PRI_BT2020 : AVCOL_PRI_BT709;
        par->color_trc=color==HDR10 ? AVCOL_TRC_SMPTE2084 : AVCOL_TRC_BT709;
        par->color_space=color==HDR10 ? AVCOL_SPC_BT2020_NCL : AVCOL_SPC_BT709;
        if (kind<vp::VP8) headers(data,n);
        if (sound) {
            auto enc=avcodec_find_encoder(AV_CODEC_ID_AAC);
            VALID(enc);
            aac.reset(avcodec_alloc_context3(enc));
            VALID(aac);
            aac->sample_rate=48000;
            aac->sample_fmt=AV_SAMPLE_FMT_FLTP;
            av_channel_layout_default(&aac->ch_layout,2);
            aac->time_base=samples;
            aac->bit_rate=160000;
            aac->flags|=AV_CODEC_FLAG_GLOBAL_HEADER;
            ff::check(avcodec_open2(aac.get(),enc,nullptr));
            audio=avformat_new_stream(out,nullptr);
            VALID(audio);
            audio->time_base=samples;
            ff::check(avcodec_parameters_from_context(audio->codecpar,aac.get()));
            pcm.reset(av_frame_alloc());
            VALID(pcm && aac->frame_size==1024);
            pcm->nb_samples=aac->frame_size;
            pcm->sample_rate=48000;
            pcm->format=AV_SAMPLE_FMT_FLTP;
            av_channel_layout_default(&pcm->ch_layout,2);
            ff::check(av_frame_get_buffer(pcm.get(),0));
        }
        ff::check(avformat_write_header(out,nullptr));
    }
    void send(AVPacket *p,AVStream *st,AVRational base) {
        p->stream_index=st->index;
        av_packet_rescale_ts(p,base,st->time_base);
        ff::check(av_interleaved_write_frame(out,p));
        ff::check(io->error);
    }
    void picture(const uint8_t *data,int n,int64_t t,bool key) {
        auto p=packet(data,n);
        lastVideo=std::max(t,lastVideo+1000);
        p->pts=p->dts=lastVideo;
        p->duration=1000000/video->avg_frame_rate.num;
        if (key) p->flags|=AV_PKT_FLAG_KEY;
        send(p.get(),video,micros);
    }
    void encode(AVFrame *f) {
        ff::check(avcodec_send_frame(aac.get(),f));
        ff::Packet p(av_packet_alloc());
        VALID(p);
        for (;;) {
            int rc=avcodec_receive_packet(aac.get(),p.get());
            if (rc==AVERROR(EAGAIN) || rc==AVERROR_EOF) break;
            ff::check(rc);
            send(p.get(),audio,samples);
        }
    }
    void flushAudio() {
        if (!filled) return;
        for(int ch=0;ch<2;ch++)
            std::fill_n((float*)pcm->data[ch]+filled,1024-filled,0.f);
        pcm->pts=cursor-filled;
        cursor+=1024-filled;
        encode(pcm.get());
        filled=0;
    }
    void sound(const int16_t *data,int64_t t) {
        VALID(audio && data);
        auto start=av_rescale_q(t,micros,samples);
        if (!cursor || start>cursor+2400) {
            flushAudio();
            cursor=std::max(cursor,start);
        }
        for(int i=0;i<960;++i) {
            if (!filled) ff::check(av_frame_make_writable(pcm.get()));
            for(int ch=0;ch<2;++ch) ((float*)pcm->data[ch])[filled]=data[2*i+ch]/32768.f;
            ++filled; ++cursor;
            if (filled==1024) flushAudio();
        }
    }
    void finish() {
        if (audio) { flushAudio(); encode(nullptr); }
        ff::check(av_write_trailer(out));
        avio_flush(io);
        ff::check(io->error);
    }
};
}
API recording::Writer *bw_rec_open(HANDLE file,UINT mp4,UINT kind,UINT color,UINT w,UINT h,UINT fps,UINT sound,const uint8_t *key,int n) {
    try {
        auto writer=std::make_unique<recording::Writer>(file);
        writer->init(mp4,kind,color,w,h,fps,sound,key,n);
        return writer.release();
    } catch (...) { return nullptr; }
}
API int bw_rec_write(recording::Writer *writer,const uint8_t *data,int n,int64_t t,int flags) {
    try {
        VALID(writer && t>=0);
        if (flags==2) { VALID(n==3840); writer->sound((const int16_t*)data,t); }
        else writer->picture(data,n,t,flags!=0);
        return 1;
    } catch (...) { return 0; }
}
API int bw_rec_close(recording::Writer *writer) {
    std::unique_ptr<recording::Writer> owner(writer);
    try { owner->finish(); return 1; } catch (...) { return 0; }
}
