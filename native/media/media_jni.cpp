#include <jni.h>
#include <atomic>
#include <algorithm>
#include <vector>
#include <limits>
#include <cerrno>
#include <cmath>
#include <cstring>
#include <codecvt>
#include <locale>
#include <fcntl.h>
#include <memory>
#include <mutex>
#include <stdexcept>
#include <string>
#include <unordered_map>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <linux/fs.h>
#include <unistd.h>
extern "C" {
#include <libavformat/avformat.h>
#include <libavcodec/avcodec.h>
#include <libavutil/audio_fifo.h>
#include <libavutil/opt.h>
#include <libswresample/swresample.h>
#include <libswscale/swscale.h>
}
namespace {
constexpr int64_t MAX_BYTES = 512LL * 1024 * 1024;
struct Job { std::atomic<bool> cancelled{false}; std::atomic<int> progress{0}; std::atomic<bool> running{false}; };
std::mutex jobsMutex;
std::unordered_map<int64_t, std::shared_ptr<Job>> jobs;
std::atomic<int64_t> nextId{1};
std::shared_ptr<Job> job(int64_t id) { std::lock_guard<std::mutex> lock(jobsMutex); auto it=jobs.find(id); if(it==jobs.end()) throw std::runtime_error("Invalid media job"); return it->second; }
void check(int rc) { if(rc<0) { char text[AV_ERROR_MAX_STRING_SIZE]; av_strerror(rc,text,sizeof(text)); throw std::runtime_error(text); } }
std::string string(JNIEnv* env,jstring value) { if(!value) throw std::runtime_error("Missing argument"); const jchar* p=env->GetStringChars(value,nullptr); if(!p) throw std::runtime_error("String allocation failed"); std::u16string text(reinterpret_cast<const char16_t*>(p),env->GetStringLength(value)); env->ReleaseStringChars(value,p); std::wstring_convert<std::codecvt_utf8_utf16<char16_t>,char16_t> codec; return codec.to_bytes(text); }
void failure(JNIEnv* env,const std::exception& e) { env->ThrowNew(env->FindClass("java/io/IOException"),e.what()); }
std::string quoted(const char* p) { std::string out="\""; if(p) for(const unsigned char* c=(const unsigned char*)p; *c; ++c) { if(*c=='"'||*c=='\\') {out+='\\';out+=*c;} else if(*c<32) { const char* h="0123456789abcdef";out+="\\u00";out+=h[*c>>4];out+=h[*c&15]; } else out+=*c; } return out+'"'; }
int interrupt(void* opaque) { return static_cast<Job*>(opaque)->cancelled ? 1:0; }
void cancelled(Job& j) { if(j.cancelled) throw std::runtime_error("Conversion cancelled"); }
struct Claim { Job& j; explicit Claim(Job& value):j(value){bool expected=false;if(!j.running.compare_exchange_strong(expected,true))throw std::runtime_error("Job already running");}~Claim(){j.running=false;} };
struct Context {
 AVFormatContext* in=nullptr; AVFormatContext* out=nullptr; AVCodecContext* decoder=nullptr; AVCodecContext* encoder=nullptr; SwrContext* swr=nullptr; AVAudioFifo* fifo=nullptr;
 int inputFd=-1; int64_t inputSize=0; AVIOContext* inputIo=nullptr;
 static int read(void* opaque,uint8_t* data,int size){auto c=static_cast<Context*>(opaque);if(c->active->cancelled)return AVERROR_EXIT;auto pos=lseek(c->inputFd,0,SEEK_CUR);if(pos<0)return AVERROR(errno);int wanted=int(std::min<int64_t>(size,c->inputSize-pos));if(wanted<=0)return AVERROR_EOF;ssize_t n=::read(c->inputFd,data,wanted);return n<0?AVERROR(errno):(n==0?AVERROR_EOF:int(n));}
 static int64_t inputSeek(void* opaque,int64_t offset,int whence){auto c=static_cast<Context*>(opaque);if(whence==AVSEEK_SIZE)return c->inputSize;auto result=lseek(c->inputFd,offset,whence & ~AVSEEK_FORCE);return result<0?AVERROR(errno):result;}
 int inputRate=0; int inputFormat=-1; AVChannelLayout inputLayout{};
 AVPacket* packet=av_packet_alloc(); AVFrame* frame=av_frame_alloc(); std::string temporary; int fd=-1; Job* active=nullptr;
 static int write(void* opaque,const uint8_t* data,int size){auto c=static_cast<Context*>(opaque);if(c->active->cancelled)return AVERROR_EXIT;auto pos=lseek(c->fd,0,SEEK_CUR);if(size<0||pos<0||pos>2*MAX_BYTES||size>2*MAX_BYTES-pos)return AVERROR(ENOSPC);int done=0;while(done<size){ssize_t n=::write(c->fd,data+done,size-done);if(n<0&&errno==EINTR)continue;if(n<=0)return AVERROR(errno?errno:EIO);done+=n;}return done;}
 static int64_t seek(void* opaque,int64_t offset,int whence){auto c=static_cast<Context*>(opaque);if(whence==AVSEEK_SIZE){struct stat st{};return fstat(c->fd,&st)==0?st.st_size:AVERROR(errno);}whence &= ~AVSEEK_FORCE;int64_t base=0;if(whence==SEEK_CUR)base=lseek(c->fd,0,SEEK_CUR);else if(whence==SEEK_END){struct stat st{};if(fstat(c->fd,&st)!=0)return AVERROR(errno);base=st.st_size;}else if(whence!=SEEK_SET)return AVERROR(EINVAL);if(base<0||offset < -base||offset>2*MAX_BYTES-base)return AVERROR(EINVAL);auto result=lseek(c->fd,base+offset,SEEK_SET);return result<0?AVERROR(errno):result;}
 void closeOutput(){if(out&&out->pb){avio_flush(out->pb);int error=out->pb->error;av_freep(&out->pb->buffer);avio_context_free(&out->pb);if(fd>=0){int result=::close(fd);fd=-1;if(result<0&&error>=0)error=AVERROR(errno);}check(error);} }

 ~Context(){ if(out && out->pb){av_freep(&out->pb->buffer);avio_context_free(&out->pb);} if(fd>=0)::close(fd); avformat_free_context(out); avformat_close_input(&in);if(inputIo){av_freep(&inputIo->buffer);avio_context_free(&inputIo);}if(inputFd>=0)::close(inputFd); avcodec_free_context(&decoder); avcodec_free_context(&encoder); swr_free(&swr); av_audio_fifo_free(fifo);av_channel_layout_uninit(&inputLayout); av_packet_free(&packet); av_frame_free(&frame); if(!temporary.empty()) unlink(temporary.c_str()); }
};
void open(Context& c,const std::string& path,Job& j,int64_t limit=MAX_BYTES,bool verification=false) {
 cancelled(j);
 c.inputFd=::open(path.c_str(),O_RDONLY|O_NOFOLLOW|O_NONBLOCK|O_CLOEXEC);struct stat st{}; if(c.inputFd<0 || fstat(c.inputFd,&st)!=0 || !S_ISREG(st.st_mode) || st.st_size<=0 || st.st_size>limit) throw std::runtime_error("Input must be a regular local file of 1..512 MiB");
 c.in=avformat_alloc_context(); if(!c.in||!c.packet||!c.frame) throw std::runtime_error("Allocation failed"); c.in->interrupt_callback={interrupt,&j};c.active=&j;c.inputSize=st.st_size;auto buffer=(unsigned char*)av_malloc(32768);if(!buffer)throw std::runtime_error("Allocation failed");c.inputIo=avio_alloc_context(buffer,32768,0,&c,Context::read,nullptr,Context::inputSeek);if(!c.inputIo){av_free(buffer);throw std::runtime_error("Allocation failed");}c.in->pb=c.inputIo;c.in->flags|=AVFMT_FLAG_CUSTOM_IO;
 // A single encoded JPEG probes as jpeg_pipe (not the mjpeg stream demuxer).
 // Permit it only when validating our own temporary output; input policy is unchanged.
 AVDictionary* options=nullptr; av_dict_set(&options,"max_streams","32",0);av_dict_set(&options,"max_pixels","33554432",0); av_dict_set(&options,"protocol_whitelist","file",0); av_dict_set(&options,"format_whitelist",verification?"mov,matroska,webm,avi,flv,mpeg,mpegts,mp3,wav,aiff,flac,aac,ogg,asf,mjpeg,jpeg_pipe":"mov,matroska,webm,avi,flv,mpeg,mpegts,mp3,wav,aiff,flac,aac,ogg,asf",0);
 av_dict_set(&options,"probesize","5242880",0); av_dict_set(&options,"analyzeduration","5000000",0);
 int rc=avformat_open_input(&c.in,path.c_str(),nullptr,&options); av_dict_free(&options); check(rc); AVDictionary** decoderOptions=(AVDictionary**)av_calloc(c.in->nb_streams,sizeof(*decoderOptions));if(!decoderOptions&&c.in->nb_streams)throw std::runtime_error("Allocation failed");unsigned count=c.in->nb_streams;for(unsigned i=0;i<count;i++)av_dict_set(&decoderOptions[i],"max_pixels","33554432",0);rc=avformat_find_stream_info(c.in,decoderOptions);for(unsigned i=0;i<count;i++)av_dict_free(&decoderOptions[i]);av_free(decoderOptions);check(rc);
 if(c.in->nb_streams==0 || c.in->nb_streams>32 || c.in->duration>6LL*3600*AV_TIME_BASE) throw std::runtime_error("Media exceeds stream/duration limit");
 for(unsigned i=0;i<c.in->nb_streams;i++){ auto p=c.in->streams[i]->codecpar; if(p->width>8192||p->height>8192||int64_t(p->width)*p->height>33554432 || p->sample_rate>192000 || p->ch_layout.nb_channels>8) throw std::runtime_error("Media dimensions or audio layout exceed limits"); }
}
void progress(Context& c,Job& j,const AVPacket* p){
 cancelled(j);
 if(p->stream_index<0||p->stream_index>=int(c.in->nb_streams))throw std::runtime_error("Invalid packet stream");
 if(p->flags&AV_PKT_FLAG_CORRUPT)throw std::runtime_error("Corrupt media packet");
 if(c.in->duration>0 && p->pts!=AV_NOPTS_VALUE){
  int64_t us=av_rescale_q(p->pts,c.in->streams[p->stream_index]->time_base,AV_TIME_BASE_Q);
  int64_t start=c.in->start_time==AV_NOPTS_VALUE?0:c.in->start_time;
  // Subtract only after bounding both timestamps; malformed timestamps must not overflow.
  if(us!=AV_NOPTS_VALUE&&us>start){
   uint64_t elapsed=uint64_t(us)-uint64_t(start);
   int64_t bounded=int64_t(std::min<uint64_t>(elapsed,uint64_t(c.in->duration)));
   j.progress=std::max(j.progress.load(),int(std::min<int64_t>(99,av_rescale(bounded,100,c.in->duration))));
  }
 }
 if(c.out && c.out->pb && avio_tell(c.out->pb)>2*MAX_BYTES) throw std::runtime_error("Output exceeds 1 GiB limit");
}
void output(Context& c,const std::string& path,const char* format,Job& j) {
 struct stat st{}; if(lstat(path.c_str(),&st)==0) throw std::runtime_error("Output already exists"); if(errno!=ENOENT)throw std::runtime_error("Cannot check output destination");
 std::string candidate=path+".hori-XXXXXX"; c.fd=mkstemp(candidate.data()); if(c.fd<0) throw std::runtime_error("Cannot create output temporary file"); c.temporary=std::move(candidate);
 check(avformat_alloc_output_context2(&c.out,nullptr,format,c.temporary.c_str())); c.out->interrupt_callback={interrupt,&j};c.active=&j;auto buffer=(unsigned char*)av_malloc(32768);if(!buffer)throw std::runtime_error("Allocation failed");c.out->pb=avio_alloc_context(buffer,32768,1,&c,nullptr,Context::write,Context::seek);if(!c.out->pb){av_free(buffer);throw std::runtime_error("Allocation failed");}c.out->flags|=AVFMT_FLAG_CUSTOM_IO;
}
void finish(Context& c,const std::string& path,Job& j){ check(av_write_trailer(c.out)); c.closeOutput(); cancelled(j);{Context verify;open(verify,c.temporary,j,2*MAX_BYTES,true);if(verify.in->nb_streams!=c.out->nb_streams)throw std::runtime_error("Output stream validation failed");for(unsigned i=0;i<c.out->nb_streams;i++){auto expected=c.out->streams[i]->codecpar;auto actual=verify.in->streams[i]->codecpar;if(actual->codec_id!=expected->codec_id||actual->codec_type!=expected->codec_type)throw std::runtime_error("Output codec validation failed");if(expected->codec_type==AVMEDIA_TYPE_VIDEO&&(actual->width!=expected->width||actual->height!=expected->height))throw std::runtime_error("Output video dimensions validation failed");}}cancelled(j); if(syscall(SYS_renameat2,AT_FDCWD,c.temporary.c_str(),AT_FDCWD,path.c_str(),RENAME_NOREPLACE)!=0) throw std::runtime_error(std::string("Cannot atomically publish output without overwriting: ")+std::strerror(errno)); c.temporary.clear(); j.progress=100; }
void remux(Context& c,const std::string& path,const std::string& format,Job& j){
 if(format!="mp4"&&format!="matroska"&&format!="mov"&&format!="avi"&&format!="webm"&&format!="mpegts") throw std::runtime_error("Unsupported remux container");
 output(c,path,format.c_str(),j);
 for(unsigned i=0;i<c.in->nb_streams;i++){ AVStream* src=c.in->streams[i]; if(src->codecpar->codec_type!=AVMEDIA_TYPE_AUDIO && src->codecpar->codec_type!=AVMEDIA_TYPE_VIDEO) throw std::runtime_error("Remux refuses subtitle/data/attachment streams; no streams are silently discarded"); if(avformat_query_codec(c.out->oformat,src->codecpar->codec_id,FF_COMPLIANCE_NORMAL)<=0) throw std::runtime_error("Container cannot carry every input codec"); AVStream* dst=avformat_new_stream(c.out,nullptr); if(!dst) throw std::runtime_error("Allocation failed"); check(avcodec_parameters_copy(dst->codecpar,src->codecpar)); dst->codecpar->codec_tag=0; dst->time_base=src->time_base; dst->disposition=src->disposition; av_dict_copy(&dst->metadata,src->metadata,0); }
 av_dict_copy(&c.out->metadata,c.in->metadata,0); check(avformat_write_header(c.out,nullptr));
 std::vector<bool> payload(c.in->nb_streams,false);
 int rc; while((rc=av_read_frame(c.in,c.packet))>=0){ progress(c,j,c.packet); if(c.packet->size>0)payload[c.packet->stream_index]=true; auto src=c.in->streams[c.packet->stream_index]; auto dst=c.out->streams[c.packet->stream_index]; av_packet_rescale_ts(c.packet,src->time_base,dst->time_base); c.packet->pos=-1; check(av_interleaved_write_frame(c.out,c.packet)); av_packet_unref(c.packet); } if(rc!=AVERROR_EOF) check(rc); if(std::find(payload.begin(),payload.end(),false)!=payload.end())throw std::runtime_error("Input contains an empty media stream"); finish(c,path,j);
}
void encoded(Context& c,AVFrame* frame){ cancelled(*c.active); check(avcodec_send_frame(c.encoder,frame)); AVPacket* p=av_packet_alloc(); if(!p) throw std::runtime_error("Allocation failed"); int rc; while((rc=avcodec_receive_packet(c.encoder,p))>=0){ if(c.encoder->codec_id==AV_CODEC_ID_MPEG4&&p->duration<=0)p->duration=1; av_packet_rescale_ts(p,c.encoder->time_base,c.out->streams[0]->time_base); p->stream_index=0; int w=av_interleaved_write_frame(c.out,p); av_packet_unref(p); if(w<0){av_packet_free(&p);check(w);} } av_packet_free(&p); if(rc!=AVERROR(EAGAIN)&&rc!=AVERROR_EOF) check(rc); }
void drain(Context& c,bool final,int64_t& pts,Job& j){ int block=c.encoder->frame_size?c.encoder->frame_size:1024; while(av_audio_fifo_size(c.fifo)>=block || (final && av_audio_fifo_size(c.fifo)>0)){ cancelled(j); AVFrame* f=av_frame_alloc(); if(!f) throw std::runtime_error("Allocation failed"); f->nb_samples=std::min(block,av_audio_fifo_size(c.fifo)); f->format=c.encoder->sample_fmt; f->sample_rate=c.encoder->sample_rate; av_channel_layout_copy(&f->ch_layout,&c.encoder->ch_layout); f->pts=pts; int rc=av_frame_get_buffer(f,0); if(rc<0){av_frame_free(&f);check(rc);} av_audio_fifo_read(c.fifo,(void**)f->data,f->nb_samples); pts+=f->nb_samples; try { encoded(c,f); } catch(...) {av_frame_free(&f);throw;} av_frame_free(&f); } }
void resample(Context& c,AVFrame* f,int64_t& pts,Job& j){ cancelled(j); if(f&&(f->flags&AV_FRAME_FLAG_CORRUPT))throw std::runtime_error("Corrupt decoded audio"); if(f&&(f->sample_rate!=c.inputRate||f->format!=c.inputFormat||av_channel_layout_compare(&f->ch_layout,&c.inputLayout)!=0))throw std::runtime_error("Audio parameters changed mid-stream");int count=int(av_rescale_rnd(swr_get_delay(c.swr,c.inputRate)+(f?f->nb_samples:0),c.encoder->sample_rate,c.inputRate,AV_ROUND_UP)); if(count==0)return; uint8_t** samples=nullptr; check(av_samples_alloc_array_and_samples(&samples,nullptr,c.encoder->ch_layout.nb_channels,count,c.encoder->sample_fmt,0)); int n=swr_convert(c.swr,samples,count,f?(const uint8_t**)f->extended_data:nullptr,f?f->nb_samples:0); if(n>=0) { int rc=av_audio_fifo_realloc(c.fifo,av_audio_fifo_size(c.fifo)+n); if(rc>=0) rc=av_audio_fifo_write(c.fifo,(void**)samples,n); av_freep(&samples[0]); av_freep(&samples); check(rc); } else {av_freep(&samples[0]);av_freep(&samples);check(n);} drain(c,false,pts,j); }
void thumbnail(Context& c,const std::string& path,Job& j){
 int index=av_find_best_stream(c.in,AVMEDIA_TYPE_VIDEO,-1,-1,nullptr,0);check(index);auto par=c.in->streams[index]->codecpar;const AVCodec* dec=avcodec_find_decoder(par->codec_id);const AVCodec* enc=avcodec_find_encoder(AV_CODEC_ID_MJPEG);if(!dec||!enc)throw std::runtime_error("Thumbnail codec unavailable");c.decoder=avcodec_alloc_context3(dec);c.encoder=avcodec_alloc_context3(enc);if(!c.decoder||!c.encoder)throw std::runtime_error("Allocation failed");check(avcodec_parameters_to_context(c.decoder,par));c.decoder->max_pixels=33554432;c.decoder->thread_count=2;c.decoder->err_recognition=AV_EF_CRCCHECK|AV_EF_BITSTREAM|AV_EF_BUFFER|AV_EF_EXPLODE;check(avcodec_open2(c.decoder,dec,nullptr));bool found=false;int rc;while(!found && (rc=av_read_frame(c.in,c.packet))>=0){cancelled(j);if(c.packet->stream_index==index){check(avcodec_send_packet(c.decoder,c.packet));rc=avcodec_receive_frame(c.decoder,c.frame);if(rc>=0)found=true;else if(rc!=AVERROR(EAGAIN))check(rc);}av_packet_unref(c.packet);}if(!found){if(rc!=AVERROR_EOF)check(rc);check(avcodec_send_packet(c.decoder,nullptr));check(avcodec_receive_frame(c.decoder,c.frame));found=true;}if(c.frame->width<=0||c.frame->height<=0||c.frame->width>8192||c.frame->height>8192||int64_t(c.frame->width)*c.frame->height>33554432)throw std::runtime_error("Decoded frame dimensions exceed limits");
 output(c,path,"mjpeg",j);c.encoder->width=std::max(2,(std::min(1280,c.frame->width)/2)*2);c.encoder->height=std::max(2,int(int64_t(c.frame->height)*c.encoder->width/c.frame->width)/2*2);c.encoder->pix_fmt=AV_PIX_FMT_YUVJ420P;c.encoder->time_base={1,25};check(avcodec_open2(c.encoder,enc,nullptr));auto dst=avformat_new_stream(c.out,nullptr);if(!dst)throw std::runtime_error("Allocation failed");check(avcodec_parameters_from_context(dst->codecpar,c.encoder));dst->time_base=c.encoder->time_base;AVDictionary* opts=nullptr;av_dict_set(&opts,"update","1",0);rc=avformat_write_header(c.out,&opts);av_dict_free(&opts);check(rc);
 AVFrame* f=av_frame_alloc();if(!f)throw std::runtime_error("Allocation failed");f->width=c.encoder->width;f->height=c.encoder->height;f->format=c.encoder->pix_fmt;f->pts=0;rc=av_frame_get_buffer(f,32);if(rc<0){av_frame_free(&f);check(rc);}SwsContext* scale=sws_getContext(c.frame->width,c.frame->height,(AVPixelFormat)c.frame->format,f->width,f->height,(AVPixelFormat)f->format,SWS_BILINEAR,nullptr,nullptr,nullptr);if(!scale){av_frame_free(&f);throw std::runtime_error("Cannot scale thumbnail");}sws_scale(scale,c.frame->data,c.frame->linesize,0,c.frame->height,f->data,f->linesize);sws_freeContext(scale);try{encoded(c,f);}catch(...){av_frame_free(&f);throw;}av_frame_free(&f);encoded(c,nullptr);finish(c,path,j);
}
// Stage 7 video contract: MPEG-4 Part 2 in MP4; exact requested dimensions
// (stretch, no crop/rotation), square pixels, progressive 8-bit SDR YUV420P.
// Exactly one video and zero or more AAC tracks; every other stream is rejected.
// Timestamps must be present and ordered. Video starts on the first CFR grid tick
// at/after its original PTS, never rebased to zero; AAC PTS/DTS/duration and packet
// side data are copied. MP4 edit lists preserve offsets and AAC encoder priming.
// Hold-last-frame CFR sampling drops/duplicates frames; no interpolation. A known
// video stream duration is required to bound the final hold. Gaps >10s are rejected.
// Existing local-file, duration, output-size, cancellation and no-overwrite limits
// apply. No HDR, interlacing, anamorphic pixels, display matrices, chapters,
// program maps or codec changes. Start/end rounding is less than one output frame;
// bitrate is an encoder target, not a guaranteed measured bitrate.
void video(Context& c,const std::string& path,int width,int height,int bitrate,int fps,Job& j){
 if(width<2||width>1920||(width&1)||height<2||height>1080||(height&1)||bitrate<64000||bitrate>20000000||fps<1||fps>60)
  throw std::runtime_error("Video requires even 2..1920 x 2..1080, 64000..20000000 bps and integer 1..60 fps");
 if(c.in->nb_chapters||c.in->nb_programs)throw std::runtime_error("Video conversion does not support chapters or program maps");
 int index=-1;
 for(unsigned i=0;i<c.in->nb_streams;i++){
  auto src=c.in->streams[i];auto p=src->codecpar;
  if(p->codec_type==AVMEDIA_TYPE_VIDEO){
   if(index>=0||(src->disposition&AV_DISPOSITION_ATTACHED_PIC))throw std::runtime_error("Exactly one non-attached video is required");
   index=int(i);
  }else if(p->codec_type!=AVMEDIA_TYPE_AUDIO||p->codec_id!=AV_CODEC_ID_AAC||p->extradata_size<=0)
   throw std::runtime_error("Video conversion accepts only video and MP4-ready AAC audio; no streams are discarded");
 }
 if(index<0)throw std::runtime_error("No video stream");
 auto src=c.in->streams[index];auto par=src->codecpar;
 if(src->time_base.num<=0||src->time_base.den<=0||src->start_time==AV_NOPTS_VALUE||src->start_time<0||src->duration<=0||src->duration==AV_NOPTS_VALUE)
  throw std::runtime_error("Video requires a nonnegative start and a known duration");
 const int64_t maxTime=6LL*3600*AV_TIME_BASE;
 int64_t startUs=av_rescale_q(src->start_time,src->time_base,AV_TIME_BASE_Q);
 int64_t durationUs=av_rescale_q(src->duration,src->time_base,AV_TIME_BASE_Q);
 if(startUs<0||startUs>maxTime||durationUs<=0||durationUs>maxTime-startUs)throw std::runtime_error("Video timeline exceeds six hours");
 if(src->start_time>std::numeric_limits<int64_t>::max()-src->duration)throw std::runtime_error("Video timestamp overflow");
 const int64_t endPts=src->start_time+src->duration;
 auto square=[](AVRational r){return r.num==0||(r.num>0&&r.num==r.den);};
 if(!square(src->sample_aspect_ratio)||!square(par->sample_aspect_ratio)||av_dict_get(src->metadata,"rotate",nullptr,0))
  throw std::runtime_error("Rotation and nonsquare pixels are unsupported");
#if LIBAVCODEC_VERSION_MAJOR >= 61
 if(av_packet_side_data_get(par->coded_side_data,par->nb_coded_side_data,AV_PKT_DATA_DISPLAYMATRIX))
#else
 size_t matrixSize=0;
 if(av_stream_get_side_data(src,AV_PKT_DATA_DISPLAYMATRIX,&matrixSize))
#endif
  throw std::runtime_error("Display matrices are unsupported");
 if(par->field_order!=AV_FIELD_UNKNOWN&&par->field_order!=AV_FIELD_PROGRESSIVE)throw std::runtime_error("Interlaced video is unsupported");
 auto sdr=[](AVColorTransferCharacteristic t){return t==AVCOL_TRC_UNSPECIFIED||t==AVCOL_TRC_BT709||t==AVCOL_TRC_SMPTE170M||t==AVCOL_TRC_GAMMA22||t==AVCOL_TRC_GAMMA28;};
 auto matrix=[](AVColorSpace s){return s==AVCOL_SPC_UNSPECIFIED||s==AVCOL_SPC_BT709||s==AVCOL_SPC_BT470BG||s==AVCOL_SPC_SMPTE170M;};
 if(!sdr(par->color_trc)||!matrix(par->color_space)||par->color_range==AVCOL_RANGE_JPEG)throw std::runtime_error("Only limited-range SDR video is supported");
 const AVCodec* dec=avcodec_find_decoder(par->codec_id);const AVCodec* enc=avcodec_find_encoder(AV_CODEC_ID_MPEG4);
 if(!dec||!enc)throw std::runtime_error("Video decoder or native MPEG-4 encoder unavailable");
 c.decoder=avcodec_alloc_context3(dec);c.encoder=avcodec_alloc_context3(enc);
 if(!c.decoder||!c.encoder)throw std::runtime_error("Allocation failed");
 check(avcodec_parameters_to_context(c.decoder,par));c.decoder->pkt_timebase=src->time_base;c.decoder->max_pixels=33554432;c.decoder->thread_count=2;c.decoder->err_recognition=AV_EF_CRCCHECK|AV_EF_BITSTREAM|AV_EF_BUFFER|AV_EF_EXPLODE;
 check(avcodec_open2(c.decoder,dec,nullptr));
 output(c,path,"mp4",j);c.out->avoid_negative_ts=AVFMT_AVOID_NEG_TS_DISABLED;
 c.encoder->width=width;c.encoder->height=height;c.encoder->pix_fmt=AV_PIX_FMT_YUV420P;
 c.encoder->time_base={1,fps};c.encoder->framerate={fps,1};c.encoder->sample_aspect_ratio={1,1};
 c.encoder->bit_rate=bitrate;c.encoder->gop_size=fps*2;c.encoder->max_b_frames=0;c.encoder->thread_count=2;
 c.encoder->color_range=AVCOL_RANGE_MPEG;c.encoder->colorspace=par->color_space;c.encoder->color_trc=par->color_trc;c.encoder->color_primaries=par->color_primaries;
 if(c.out->oformat->flags&AVFMT_GLOBALHEADER)c.encoder->flags|=AV_CODEC_FLAG_GLOBAL_HEADER;
 check(avcodec_open2(c.encoder,enc,nullptr));
 // encoded() writes stream zero; keep an explicit map for audio in any input order.
 auto dst=avformat_new_stream(c.out,nullptr);if(!dst)throw std::runtime_error("Allocation failed");
 check(avcodec_parameters_from_context(dst->codecpar,c.encoder));dst->time_base=c.encoder->time_base;dst->avg_frame_rate={fps,1};dst->sample_aspect_ratio={1,1};dst->disposition=src->disposition;
 check(av_dict_copy(&dst->metadata,src->metadata,0));
 std::vector<int> mapping(c.in->nb_streams,-1);mapping[index]=0;
 std::vector<int64_t> audioDts(c.in->nb_streams,AV_NOPTS_VALUE);
 for(unsigned i=0;i<c.in->nb_streams;i++)if(int(i)!=index){
  auto a=c.in->streams[i];if(a->time_base.num<=0||a->time_base.den<=0)throw std::runtime_error("Invalid audio time base");
  auto b=avformat_new_stream(c.out,nullptr);if(!b)throw std::runtime_error("Allocation failed");mapping[i]=b->index;
  check(avcodec_parameters_copy(b->codecpar,a->codecpar));b->codecpar->codec_tag=0;b->time_base=a->time_base;b->disposition=a->disposition;
  check(av_dict_copy(&b->metadata,a->metadata,0));
 }
 check(av_dict_copy(&c.out->metadata,c.in->metadata,0));
 AVDictionary* opts=nullptr;av_dict_set(&opts,"use_editlist","1",0);int rc=avformat_write_header(c.out,&opts);av_dict_free(&opts);check(rc);
 struct Pictures {AVFrame* held=av_frame_alloc();SwsContext* scale=nullptr;~Pictures(){av_frame_free(&held);sws_freeContext(scale);}} pictures;
 if(!pictures.held)throw std::runtime_error("Allocation failed");
 pictures.held->width=width;pictures.held->height=height;pictures.held->format=AV_PIX_FMT_YUV420P;
 pictures.held->duration=1;pictures.held->time_base=c.encoder->time_base;
 pictures.held->sample_aspect_ratio={1,1};pictures.held->color_range=c.encoder->color_range;pictures.held->colorspace=c.encoder->colorspace;
 pictures.held->color_trc=c.encoder->color_trc;pictures.held->color_primaries=c.encoder->color_primaries;
 check(av_frame_get_buffer(pictures.held,32));
 int64_t previousPts=AV_NOPTS_VALUE,nextTick=0,emitted=0;int sourceFormat=-1,sourceWidth=0,sourceHeight=0;
 auto emitUntil=[&](int64_t boundary){
  // Rescale directly from source ticks: a microsecond intermediate would move
  // exact 30/60 fps boundaries and incorrectly hold/drop frames.
  int64_t stop=av_rescale_q_rnd(boundary,src->time_base,c.encoder->time_base,AV_ROUND_UP);
  while(nextTick<stop){cancelled(j);pictures.held->pts=nextTick++;encoded(c,pictures.held);if(++emitted>6LL*3600*fps)throw std::runtime_error("Video frame limit exceeded");}
 };
 auto receive=[&](){
  int result;
  while((result=avcodec_receive_frame(c.decoder,c.frame))>=0){
   cancelled(j);auto f=c.frame;
   if(f->flags&AV_FRAME_FLAG_CORRUPT)throw std::runtime_error("Corrupt decoded video");
   if(f->best_effort_timestamp==AV_NOPTS_VALUE)throw std::runtime_error("Video frame has no presentation timestamp");
   int64_t timestamp=f->best_effort_timestamp;
   if(timestamp<src->start_time||timestamp>=endPts||(previousPts!=AV_NOPTS_VALUE&&(timestamp<=previousPts||av_compare_ts(timestamp-previousPts,src->time_base,10,AVRational{1,1})>0)))
    throw std::runtime_error("Video timestamps must increase within the declared duration with gaps <=10s");
   if(f->width<=0||f->height<=0||f->width>8192||f->height>8192||int64_t(f->width)*f->height>33554432||f->format!=AV_PIX_FMT_YUV420P||!square(f->sample_aspect_ratio)||!sdr(f->color_trc)||!matrix(f->colorspace)||f->color_range==AVCOL_RANGE_JPEG)
    throw std::runtime_error("Decoded video must be square-pixel, limited-range 8-bit SDR YUV420P");
#if LIBAVUTIL_VERSION_MAJOR >= 58
   if(f->flags&AV_FRAME_FLAG_INTERLACED)throw std::runtime_error("Interlaced frames are unsupported");
#else
   if(f->interlaced_frame)throw std::runtime_error("Interlaced frames are unsupported");
#endif
   if(av_frame_get_side_data(f,AV_FRAME_DATA_DISPLAYMATRIX)||av_frame_get_side_data(f,AV_FRAME_DATA_MASTERING_DISPLAY_METADATA)||av_frame_get_side_data(f,AV_FRAME_DATA_CONTENT_LIGHT_LEVEL))
    throw std::runtime_error("Frame rotation and HDR metadata are unsupported");
   if(previousPts==AV_NOPTS_VALUE){
    sourceFormat=f->format;sourceWidth=f->width;sourceHeight=f->height;
    nextTick=av_rescale_q_rnd(f->best_effort_timestamp,src->time_base,c.encoder->time_base,AV_ROUND_UP);
    pictures.scale=sws_getContext(f->width,f->height,AV_PIX_FMT_YUV420P,width,height,AV_PIX_FMT_YUV420P,SWS_BICUBIC,nullptr,nullptr,nullptr);
    if(!pictures.scale)throw std::runtime_error("Cannot create video scaler");
   }else{
    if(f->format!=sourceFormat||f->width!=sourceWidth||f->height!=sourceHeight)throw std::runtime_error("Video parameters changed mid-stream");
    emitUntil(f->best_effort_timestamp);
   }
   if(f->colorspace!=par->color_space||f->color_trc!=par->color_trc||f->color_primaries!=par->color_primaries)
    throw std::runtime_error("Video color parameters differ from stream headers");
   check(av_frame_make_writable(pictures.held));
   if(sws_scale(pictures.scale,f->data,f->linesize,0,f->height,pictures.held->data,pictures.held->linesize)!=height)throw std::runtime_error("Incomplete scaled frame");
   previousPts=timestamp;av_frame_unref(c.frame);
  }
  if(result!=AVERROR(EAGAIN)&&result!=AVERROR_EOF)check(result);
 };
 while((rc=av_read_frame(c.in,c.packet))>=0){
  progress(c,j,c.packet);int i=c.packet->stream_index;
  if(i<0||i>=int(mapping.size()))throw std::runtime_error("Invalid packet stream");
  size_t sideSize=0;
  if(av_packet_get_side_data(c.packet,AV_PKT_DATA_NEW_EXTRADATA,&sideSize)||av_packet_get_side_data(c.packet,AV_PKT_DATA_PARAM_CHANGE,&sideSize)||av_packet_get_side_data(c.packet,AV_PKT_DATA_DISPLAYMATRIX,&sideSize))
   throw std::runtime_error("Packet codec changes and display matrices are unsupported");
  if(i==index){check(avcodec_send_packet(c.decoder,c.packet));receive();}
  else{
   auto p=c.packet;auto a=c.in->streams[i];auto b=c.out->streams[mapping[i]];
   if(p->pts==AV_NOPTS_VALUE||p->dts==AV_NOPTS_VALUE||p->duration<=0||p->pts!=p->dts||(audioDts[i]!=AV_NOPTS_VALUE&&p->dts<=audioDts[i]))
    throw std::runtime_error("AAC copy requires ordered PTS/DTS and positive durations");
   int64_t us=av_rescale_q(p->dts,a->time_base,AV_TIME_BASE_Q);
   if(us < -AV_TIME_BASE||us>maxTime||p->dts>std::numeric_limits<int64_t>::max()-p->duration||av_compare_ts(p->dts+p->duration,a->time_base,6LL*3600,AVRational{1,1})>0)throw std::runtime_error("Audio timeline is outside supported bounds");
   audioDts[i]=p->dts;av_packet_rescale_ts(p,a->time_base,b->time_base);p->stream_index=b->index;p->pos=-1;
   check(av_interleaved_write_frame(c.out,p));
  }
  av_packet_unref(c.packet);
 }
 if(rc!=AVERROR_EOF)check(rc);cancelled(j);check(avcodec_send_packet(c.decoder,nullptr));receive();
 if(previousPts==AV_NOPTS_VALUE||av_compare_ts(endPts-previousPts,src->time_base,10,AVRational{1,1})>0)throw std::runtime_error("Missing video frames or unsupported final frame duration");
 emitUntil(endPts);if(!emitted)throw std::runtime_error("Video is shorter than one requested CFR tick");
 encoded(c,nullptr);finish(c,path,j);
}
void audio(Context& c,const std::string& path,const std::string& format,int rate,int channels,int bitrate,int selected,Job& j){
 AVCodecID id; const char* mux;
 if(format=="wav"){id=AV_CODEC_ID_PCM_S16LE;mux="wav";} else if(format=="aiff"){id=AV_CODEC_ID_PCM_S16BE;mux="aiff";} else if(format=="flac"){id=AV_CODEC_ID_FLAC;mux="flac";} else if(format=="aac"){id=AV_CODEC_ID_AAC;mux="adts";} else if(format=="m4a"){id=AV_CODEC_ID_AAC;mux="ipod";} else if(format=="alac"){id=AV_CODEC_ID_ALAC;mux="ipod";} else throw std::runtime_error("Unsupported audio encoder");
 if(rate!=8000&&rate!=16000&&rate!=22050&&rate!=32000&&rate!=44100&&rate!=48000&&rate!=96000) throw std::runtime_error("Unsupported sample rate"); if(channels<1||channels>2||bitrate<32000||bitrate>320000) throw std::runtime_error("Invalid channel count or bitrate");
 int index=selected; if(index<0){ index=-1; for(unsigned i=0;i<c.in->nb_streams;i++)if(c.in->streams[i]->codecpar->codec_type==AVMEDIA_TYPE_AUDIO){ if(index>=0) throw std::runtime_error("Select an audio stream explicitly for multi-audio input"); index=int(i); } }
 if(index<0 || index>=int(c.in->nb_streams)||c.in->streams[index]->codecpar->codec_type!=AVMEDIA_TYPE_AUDIO) throw std::runtime_error("No selected audio stream");
 auto par=c.in->streams[index]->codecpar; const AVCodec* dec=avcodec_find_decoder(par->codec_id); const AVCodec* enc=avcodec_find_encoder(id); if(!dec||!enc) throw std::runtime_error("Codec unavailable"); c.decoder=avcodec_alloc_context3(dec);c.encoder=avcodec_alloc_context3(enc);if(!c.decoder||!c.encoder)throw std::runtime_error("Allocation failed"); check(avcodec_parameters_to_context(c.decoder,par)); c.decoder->max_pixels=33554432;c.decoder->thread_count=2;c.decoder->err_recognition=AV_EF_CRCCHECK|AV_EF_BITSTREAM|AV_EF_BUFFER|AV_EF_EXPLODE;check(avcodec_open2(c.decoder,dec,nullptr));
 output(c,path,mux,j); c.encoder->sample_rate=rate;c.encoder->sample_fmt=enc->sample_fmts?enc->sample_fmts[0]:AV_SAMPLE_FMT_S16;av_channel_layout_default(&c.encoder->ch_layout,channels);c.encoder->bit_rate=bitrate;c.encoder->time_base={1,rate};c.encoder->thread_count=2;if(c.out->oformat->flags&AVFMT_GLOBALHEADER)c.encoder->flags|=AV_CODEC_FLAG_GLOBAL_HEADER;check(avcodec_open2(c.encoder,enc,nullptr));
 AVStream* dst=avformat_new_stream(c.out,nullptr);if(!dst)throw std::runtime_error("Allocation failed"); dst->time_base=c.encoder->time_base;check(avcodec_parameters_from_context(dst->codecpar,c.encoder)); av_dict_copy(&c.out->metadata,c.in->metadata,0);av_dict_copy(&dst->metadata,c.in->streams[index]->metadata,0);check(avformat_write_header(c.out,nullptr));
 c.inputRate=c.decoder->sample_rate;c.inputFormat=c.decoder->sample_fmt;check(av_channel_layout_copy(&c.inputLayout,&c.decoder->ch_layout));if(c.inputRate<=0)throw std::runtime_error("Invalid audio sample rate");check(swr_alloc_set_opts2(&c.swr,&c.encoder->ch_layout,c.encoder->sample_fmt,rate,&c.decoder->ch_layout,c.decoder->sample_fmt,c.decoder->sample_rate,0,nullptr));check(swr_init(c.swr));c.fifo=av_audio_fifo_alloc(c.encoder->sample_fmt,channels,1024);if(!c.fifo)throw std::runtime_error("Allocation failed");int64_t pts=0;
 auto receive=[&](){int rc;while((rc=avcodec_receive_frame(c.decoder,c.frame))>=0){resample(c,c.frame,pts,j);av_frame_unref(c.frame);}if(rc!=AVERROR(EAGAIN)&&rc!=AVERROR_EOF)check(rc);};
 int rc;while((rc=av_read_frame(c.in,c.packet))>=0){progress(c,j,c.packet);if(c.packet->stream_index==index){check(avcodec_send_packet(c.decoder,c.packet));receive();}av_packet_unref(c.packet);}if(rc!=AVERROR_EOF)check(rc);check(avcodec_send_packet(c.decoder,nullptr));receive();resample(c,nullptr,pts,j);drain(c,true,pts,j);if(pts<=0)throw std::runtime_error("No decoded audio samples");encoded(c,nullptr);finish(c,path,j);
}
}
extern "C" JNIEXPORT jlong JNICALL Java_com_horitools_core_nativebridge_MediaNative_create(JNIEnv* e,jobject){try{ auto id=nextId++;std::lock_guard<std::mutex> lock(jobsMutex);jobs.emplace(id,std::make_shared<Job>());return id;}catch(const std::exception& x){failure(e,x);return 0;} }
extern "C" JNIEXPORT void JNICALL Java_com_horitools_core_nativebridge_MediaNative_cancel(JNIEnv* e,jobject,jlong id){try{std::lock_guard<std::mutex> lock(jobsMutex);auto it=jobs.find(id);if(it!=jobs.end())it->second->cancelled=true;}catch(const std::exception& x){failure(e,x);}}
extern "C" JNIEXPORT void JNICALL Java_com_horitools_core_nativebridge_MediaNative_release(JNIEnv* e,jobject,jlong id){try{std::lock_guard<std::mutex> lock(jobsMutex);auto it=jobs.find(id);if(it!=jobs.end()){it->second->cancelled=true;jobs.erase(it);}}catch(const std::exception& x){failure(e,x);}}
extern "C" JNIEXPORT jint JNICALL Java_com_horitools_core_nativebridge_MediaNative_progress(JNIEnv* e,jobject,jlong id){try{return job(id)->progress;}catch(const std::exception& x){failure(e,x);return 0;}}
extern "C" JNIEXPORT jstring JNICALL Java_com_horitools_core_nativebridge_MediaNative_inspect(JNIEnv* e,jobject,jlong id,jstring input){try{auto j=job(id);Claim claim(*j);Context c;open(c,string(e,input),*j);std::string s="{\"durationUs\":"+std::to_string(c.in->duration==AV_NOPTS_VALUE?-1:c.in->duration)+",\"bitrate\":"+std::to_string(c.in->bit_rate)+",\"format\":"+quoted(c.in->iformat->name)+",\"streams\":[";for(unsigned i=0;i<c.in->nb_streams;i++){auto stream=c.in->streams[i];auto p=stream->codecpar;AVRational fps=p->codec_type==AVMEDIA_TYPE_VIDEO?av_guess_frame_rate(c.in,stream,nullptr):AVRational{0,1};if(fps.num<=0||fps.den<=0)fps={0,1};if(i)s+=",";s+="{\"index\":"+std::to_string(i)+",\"startUs\":"+std::to_string(c.in->streams[i]->start_time==AV_NOPTS_VALUE?0:av_rescale_q(c.in->streams[i]->start_time,c.in->streams[i]->time_base,AV_TIME_BASE_Q))+",\"type\":"+quoted(av_get_media_type_string(p->codec_type))+",\"codec\":"+quoted(avcodec_get_name(p->codec_id))+",\"sampleRate\":"+std::to_string(p->sample_rate)+",\"channels\":"+std::to_string(p->ch_layout.nb_channels)+",\"width\":"+std::to_string(p->width)+",\"height\":"+std::to_string(p->height)+",\"bitrate\":"+std::to_string(p->bit_rate)+",\"fpsNumerator\":"+std::to_string(fps.num)+",\"fpsDenominator\":"+std::to_string(fps.den)+"}";}s+="],\"metadata\":{";const AVDictionaryEntry* tag=nullptr;bool first=true;while((tag=av_dict_get(c.in->metadata,"",tag,AV_DICT_IGNORE_SUFFIX))){if(!first)s+=",";first=false;s+=quoted(tag->key)+":"+quoted(tag->value);}s+="}}";std::wstring_convert<std::codecvt_utf8_utf16<char16_t>,char16_t> codec; auto text=codec.from_bytes(s);return e->NewString(reinterpret_cast<const jchar*>(text.data()),text.size());}catch(const std::exception& x){failure(e,x);return nullptr;}}
extern "C" JNIEXPORT void JNICALL Java_com_horitools_core_nativebridge_MediaNative_transcodeVideo(JNIEnv* e,jobject,jlong id,jstring input,jstring outputPath,jint width,jint height,jint bitrate,jint fps){try{auto j=job(id);Claim claim(*j);cancelled(*j);j->progress=0;Context c;open(c,string(e,input),*j);video(c,string(e,outputPath),width,height,bitrate,fps,*j);}catch(const std::exception& x){failure(e,x);}}
extern "C" JNIEXPORT void JNICALL Java_com_horitools_core_nativebridge_MediaNative_convert(JNIEnv* e,jobject,jlong id,jstring input,jstring outputPath,jstring format,jboolean copy,jint rate,jint channels,jint bitrate,jint stream){std::shared_ptr<Job> j;try{j=job(id);Claim claim(*j);Context c;cancelled(*j);open(c,string(e,input),*j);if(string(e,format)=="jpeg")thumbnail(c,string(e,outputPath),*j);else if(copy)remux(c,string(e,outputPath),string(e,format),*j);else audio(c,string(e,outputPath),string(e,format),rate,channels,bitrate,stream,*j);}catch(const std::exception& x){failure(e,x);}}
