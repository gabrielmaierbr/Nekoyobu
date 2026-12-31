/* Um vídeo aberto pelo FFmpeg, com as legendas desenhadas pela libass. Roda só na cópia presa do
 * programa: nada aqui abre arquivos, usa a rede ou vê a tela. */
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include <ass/ass.h>
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/display.h>
#include <libavutil/opt.h>
#include <libswresample/swresample.h>
#include <libswscale/swscale.h>

#define RATE 48000
#define BLOCK (256 * 1024)
#define MOST_TRACKS 64
#define MOST_WAITING (96LL * 1024 * 1024)
#define MOST_POINTS (8192LL * 4608)
#define MOST_FONTS (96LL * 1024 * 1024)
#define MOST_LINES 20000

typedef int (*film_read)(void *user, uint8_t *to, int len);
typedef int64_t (*film_seek)(void *user, int64_t to, int whence);

typedef struct Piece {
    int64_t at; /* em microssegundos */
    int32_t width, height, len;
    const uint8_t *data;
} Piece;

typedef struct About {
    int64_t length;
    int32_t width, height, has_sound, sound, words;
} About;

typedef struct Waiting {
    AVPacket *packet;
    struct Waiting *next;
} Waiting;

/* Os pacotes de uma faixa, à espera de alguém pedir. */
typedef struct Lane {
    int stream;
    AVCodecContext *codec;
    Waiting *first, *last;
    int64_t bytes;
    int is_draining;
} Lane;

typedef struct Words {
    int stream;
    AVCodecContext *codec;
    ASS_Track *track;
    int lines;
    /* Legenda em forma de imagem: a que está à vista. */
    AVSubtitle picture;
    int has_picture;
    int64_t from, until;
} Words;

typedef struct Film {
    AVIOContext *io;
    AVFormatContext *format;
    Lane video, audio;
    int has_ended;
    AVFrame *frame, *shown;
    struct SwsContext *scale;
    struct SwrContext *mix;
    AVChannelLayout layout;
    int mix_rate, mix_format;
    float *sound;
    int sound_room;
    uint8_t *picture, *turned;
    int width, height; /* como sai, antes de girar */
    int turn;
    int64_t skip;
    ASS_Library *library;
    ASS_Renderer *painter;
    int storage_width, storage_height;
    Words words[MOST_TRACKS];
    int word_count, word;
} Film;

static const AVRational MICRO = {1, 1000000};

static int64_t start_of(const Film *film) {
    return film->format->start_time == AV_NOPTS_VALUE ? 0 : film->format->start_time;
}

static int64_t time_of(const Film *film, int stream, int64_t pts) {
    if (pts == AV_NOPTS_VALUE) return AV_NOPTS_VALUE;
    return av_rescale_q(pts, film->format->streams[stream]->time_base, MICRO) - start_of(film);
}

static void quiet(int level, const char *format, va_list args, void *data) {
    (void)level; (void)format; (void)args; (void)data;
}

static void push(Lane *lane, AVPacket *packet) {
    Waiting *one = calloc(1, sizeof *one);
    if (!one) { av_packet_free(&packet); return; }
    one->packet = packet;
    if (lane->last) lane->last->next = one; else lane->first = one;
    lane->last = one;
    lane->bytes += packet->size;
}

static AVPacket *pop(Lane *lane) {
    Waiting *one = lane->first;
    if (!one) return NULL;
    AVPacket *packet = one->packet;
    lane->first = one->next;
    if (!lane->first) lane->last = NULL;
    lane->bytes -= packet->size;
    free(one);
    return packet;
}

static void empty(Lane *lane) {
    AVPacket *packet;
    while ((packet = pop(lane))) av_packet_free(&packet);
    lane->is_draining = 0;
}

static AVCodecContext *open_codec(const Film *film, int stream, int threads) {
    AVStream *it = film->format->streams[stream];
    const AVCodec *codec = avcodec_find_decoder(it->codecpar->codec_id);
    if (!codec) return NULL;
    AVCodecContext *context = avcodec_alloc_context3(codec);
    if (!context) return NULL;
    context->max_pixels = MOST_POINTS;
    context->thread_count = threads;
    context->pkt_timebase = it->time_base;
    if (avcodec_parameters_to_context(context, it->codecpar) < 0 || avcodec_open2(context, codec, NULL) < 0)
        avcodec_free_context(&context);
    return context;
}

static const char *tag(const AVStream *stream, const char *name) {
    const AVDictionaryEntry *entry = av_dict_get(stream->metadata, name, NULL, 0);
    return entry ? entry->value : "";
}

static int is_font(const AVStream *stream) {
    if (stream->codecpar->codec_type != AVMEDIA_TYPE_ATTACHMENT) return 0;
    if (stream->codecpar->codec_id == AV_CODEC_ID_TTF || stream->codecpar->codec_id == AV_CODEC_ID_OTF) return 1;
    const char *kind = tag(stream, "mimetype"), *name = tag(stream, "filename");
    size_t len = strlen(name);
    return strstr(kind, "font") || strstr(kind, "truetype") || strstr(kind, "opentype") ||
        (len > 4 && (!av_strcasecmp(name + len - 4, ".ttf") || !av_strcasecmp(name + len - 4, ".otf") ||
                     !av_strcasecmp(name + len - 4, ".ttc")));
}

static void add_line(Words *words, const AVSubtitle *read, int64_t from, int64_t until) {
    for (unsigned at = 0; at < read->num_rects; at++) {
        char *line = read->rects[at]->ass;
        if (!line || !words->track) continue;
        /* Um arquivo de má-fé não enche a memória de falas. */
        if (words->lines++ >= MOST_LINES) return;
        ass_process_chunk(words->track, line, (int)strlen(line), from / 1000, (until - from) / 1000);
    }
}

static void read_words(Film *film, Words *words, AVPacket *packet) {
    AVSubtitle read;
    int got = 0;
    memset(&read, 0, sizeof read);
    int64_t at = time_of(film, words->stream, packet->pts);
    int64_t lasts = av_rescale_q(packet->duration, film->format->streams[words->stream]->time_base, MICRO);
    if (at == AV_NOPTS_VALUE || avcodec_decode_subtitle2(words->codec, &read, &got, packet) < 0 || !got) return;
    int64_t from = at + read.start_display_time * 1000LL;
    if (words->track) {
        if (lasts <= 0 && read.end_display_time != UINT32_MAX) lasts = read.end_display_time * 1000LL;
        add_line(words, &read, from, at + (lasts > 0 ? lasts : 5000000));
        avsubtitle_free(&read);
        return;
    }
    if (words->has_picture) avsubtitle_free(&words->picture);
    words->picture = read;
    words->has_picture = 1;
    words->from = from;
    /* Sem fim dito, vale até a próxima. */
    words->until = read.end_display_time == UINT32_MAX || !read.end_display_time
        ? INT64_MAX : at + read.end_display_time * 1000LL;
}

/* Lê mais um pacote e o põe na faixa dele. Zero quando o arquivo acabou. */
static int fill(Film *film) {
    if (film->has_ended) return 0;
    AVPacket *packet = av_packet_alloc();
    if (!packet || av_read_frame(film->format, packet) < 0) {
        av_packet_free(&packet);
        film->has_ended = 1;
        return 0;
    }
    if (packet->stream_index == film->video.stream) push(&film->video, packet);
    else if (packet->stream_index == film->audio.stream) push(&film->audio, packet);
    else {
        for (int at = 0; at < film->word_count; at++)
            if (film->words[at].stream == packet->stream_index) read_words(film, &film->words[at], packet);
        av_packet_free(&packet);
    }
    return 1;
}

/* O próximo quadro desta faixa em `film->frame`. Zero quando acabou. */
static int decode(Film *film, Lane *lane) {
    const Lane *other = lane == &film->video ? &film->audio : &film->video;
    for (;;) {
        int got = avcodec_receive_frame(lane->codec, film->frame);
        if (got == 0) return 1;
        if (got != AVERROR(EAGAIN)) return 0;
        while (!lane->first && other->bytes < MOST_WAITING && fill(film)) {}
        AVPacket *packet = pop(lane);
        if (!packet) {
            if (lane->is_draining) return 0;
            lane->is_draining = 1;
            avcodec_send_packet(lane->codec, NULL);
            continue;
        }
        /* Um pedaço estragado não encerra o vídeo. */
        avcodec_send_packet(lane->codec, packet);
        av_packet_free(&packet);
    }
}

static int is_text(enum AVCodecID id) {
    const AVCodecDescriptor *about = avcodec_descriptor_get(id);
    return about && (about->props & AV_CODEC_PROP_TEXT_SUB);
}

static void find_words(Film *film) {
    int64_t fonts = 0;
    film->library = ass_library_init();
    if (!film->library) return;
    ass_set_message_cb(film->library, quiet, NULL);
    for (unsigned at = 0; at < film->format->nb_streams; at++) {
        AVStream *stream = film->format->streams[at];
        AVCodecParameters *about = stream->codecpar;
        if (is_font(stream) && about->extradata_size > 0 && fonts + about->extradata_size <= MOST_FONTS) {
            fonts += about->extradata_size;
            ass_add_font(film->library, tag(stream, "filename"), (const char *)about->extradata, about->extradata_size);
        }
        if (about->codec_type != AVMEDIA_TYPE_SUBTITLE || film->word_count == MOST_TRACKS) continue;
        Words *words = &film->words[film->word_count];
        words->codec = open_codec(film, at, 1);
        if (!words->codec) continue;
        words->stream = at;
        if (is_text(about->codec_id)) {
            words->track = ass_new_track(film->library);
            if (!words->track) { avcodec_free_context(&words->codec); continue; }
            if (words->codec->subtitle_header)
                ass_process_codec_private(words->track, (char *)words->codec->subtitle_header,
                                          words->codec->subtitle_header_size);
        }
        film->word_count++;
    }
}

void film_close(Film *film) {
    if (!film) return;
    empty(&film->video); empty(&film->audio);
    for (int at = 0; at < film->word_count; at++) {
        Words *words = &film->words[at];
        if (words->has_picture) avsubtitle_free(&words->picture);
        if (words->track) ass_free_track(words->track);
        avcodec_free_context(&words->codec);
    }
    if (film->painter) ass_renderer_done(film->painter);
    if (film->library) ass_library_done(film->library);
    avcodec_free_context(&film->video.codec); avcodec_free_context(&film->audio.codec);
    sws_free_context(&film->scale); swr_free(&film->mix);
    av_channel_layout_uninit(&film->layout);
    av_frame_free(&film->frame); av_frame_free(&film->shown);
    avformat_close_input(&film->format);
    if (film->io) { av_freep(&film->io->buffer); avio_context_free(&film->io); }
    free(film->sound); av_free(film->turned);
    free(film);
}

static int turn_of(const AVCodecParameters *about) {
    const AVPacketSideData *side = av_packet_side_data_get(
        about->coded_side_data, about->nb_coded_side_data, AV_PKT_DATA_DISPLAYMATRIX);
    if (!side || side->size < 36) return 0;
    double turn = -av_display_rotation_get((const int32_t *)side->data);
    if (!(turn > -3600 && turn < 3600)) return 0;
    return ((int)(turn / 90.0 + (turn < 0 ? -0.5 : 0.5)) % 4 + 4) % 4;
}

Film *film_open(void *user, film_read read, film_seek seek, int most_width, int most_height, int threads, About *about) {
    av_log_set_level(AV_LOG_QUIET);
    Film *film = calloc(1, sizeof *film);
    if (!film) return NULL;
    film->video.stream = film->audio.stream = film->word = -1;
    uint8_t *buffer = av_malloc(BLOCK);
    film->io = buffer ? avio_alloc_context(buffer, BLOCK, 0, user, read, NULL, seek) : NULL;
    film->format = avformat_alloc_context();
    film->frame = av_frame_alloc();
    film->shown = av_frame_alloc();
    if (!film->io || !film->format || !film->frame || !film->shown) { film_close(film); return NULL; }
    film->format->pb = film->io;
    film->format->probesize = 8 * 1024 * 1024;
    film->format->max_streams = 256;
    if (avformat_open_input(&film->format, NULL, NULL, NULL) < 0 || avformat_find_stream_info(film->format, NULL) < 0)
        { film_close(film); return NULL; }
    /* A capa de um álbum também é uma imagem, e não é o vídeo. */
    for (unsigned at = 0; at < film->format->nb_streams; at++)
        if (film->format->streams[at]->disposition & AV_DISPOSITION_ATTACHED_PIC)
            film->format->streams[at]->discard = AVDISCARD_ALL;
    int video = av_find_best_stream(film->format, AVMEDIA_TYPE_VIDEO, -1, -1, NULL, 0);
    if (video < 0 || !(film->video.codec = open_codec(film, video, threads))) { film_close(film); return NULL; }
    film->video.stream = video;
    int audio = av_find_best_stream(film->format, AVMEDIA_TYPE_AUDIO, -1, video, NULL, 0);
    if (audio >= 0 && (film->audio.codec = open_codec(film, audio, 1))) film->audio.stream = audio;

    AVStream *stream = film->format->streams[video];
    int64_t width = stream->codecpar->width, height = stream->codecpar->height;
    if (width <= 0 || height <= 0 || width * height > MOST_POINTS) { film_close(film); return NULL; }
    film->storage_width = (int)width; film->storage_height = (int)height;
    AVRational shape = av_guess_sample_aspect_ratio(film->format, stream, NULL);
    if (shape.num > 0 && shape.den > 0 && shape.num < 100 * (int64_t)shape.den && shape.den < 100 * (int64_t)shape.num)
        width = FFMAX(av_rescale(width, shape.num, shape.den), 2);
    film->turn = turn_of(stream->codecpar);
    if (film->turn % 2) { int swap = most_width; most_width = most_height; most_height = swap; }
    if (width > most_width) { height = av_rescale(height, most_width, width); width = most_width; }
    if (height > most_height) { width = av_rescale(width, most_height, height); height = most_height; }
    film->width = (int)FFMAX(width & ~1LL, 2); film->height = (int)FFMAX(height & ~1LL, 2);
    film->shown->format = AV_PIX_FMT_BGRA;
    film->shown->width = film->width; film->shown->height = film->height;
    film->shown->colorspace = AVCOL_SPC_RGB; film->shown->color_range = AVCOL_RANGE_JPEG;
    if (av_frame_get_buffer(film->shown, 0) < 0) { film_close(film); return NULL; }
    film->turned = av_malloc((size_t)film->width * film->height * 4);
    film->scale = sws_alloc_context();
    if (!film->turned || !film->scale) { film_close(film); return NULL; }
    film->scale->flags = SWS_BILINEAR | SWS_ACCURATE_RND;
    film->scale->threads = FFMIN(threads, 4);

    find_words(film);
    about->length = film->format->duration > 0 ? film->format->duration : 0;
    about->width = film->turn % 2 ? film->height : film->width;
    about->height = film->turn % 2 ? film->width : film->height;
    int has_audio = 0;
    for (unsigned at = 0; at < film->format->nb_streams; at++)
        has_audio |= film->format->streams[at]->codecpar->codec_type == AVMEDIA_TYPE_AUDIO;
    about->has_sound = film->audio.codec ? 1 : has_audio ? -1 : 0;
    about->sound = film->audio.stream;
    about->words = film->word_count;
    return film;
}

/* As letras de que as legendas precisam quando o vídeo não traz as dele. */
void film_font(Film *film, const char *name, const char *data, int len) {
    if (film->library) ass_add_font(film->library, name, data, len);
}

/* Depois das letras. */
void film_ready(Film *film, const char *family) {
    if (!film->library || !film->word_count || !(film->painter = ass_renderer_init(film->library))) return;
    ass_set_frame_size(film->painter, film->width, film->height);
    ass_set_storage_size(film->painter, film->storage_width, film->storage_height);
    ass_set_cache_limits(film->painter, 4000, 64);
    ass_set_fonts(film->painter, NULL, family, ASS_FONTPROVIDER_NONE, NULL, 0);
}

/* A faixa número `at` deste tipo: 0 é som, 1 é legenda. Zero quando não há mais. */
int film_track(const Film *film, int kind, int at, int *stream, int *flags, const char **language, const char **title) {
    enum AVMediaType wanted = kind ? AVMEDIA_TYPE_SUBTITLE : AVMEDIA_TYPE_AUDIO;
    for (unsigned it = 0; it < film->format->nb_streams; it++) {
        const AVStream *one = film->format->streams[it];
        if (one->codecpar->codec_type != wanted || at--) continue;
        *stream = it;
        *flags = (one->disposition & AV_DISPOSITION_DEFAULT ? 1 : 0) | (one->disposition & AV_DISPOSITION_FORCED ? 2 : 0);
        *language = tag(one, "language"); *title = tag(one, "title");
        return 1;
    }
    return 0;
}

/* Menos um tira a legenda. */
void film_choose_words(Film *film, int stream) {
    film->word = -1;
    for (int at = 0; at < film->word_count; at++) if (film->words[at].stream == stream) film->word = at;
}

/* Quem chama pula depois para o ponto em que estava. */
int film_choose_sound(Film *film, int stream) {
    if (stream < 0 || stream >= (int)film->format->nb_streams) return 0;
    if (film->format->streams[stream]->codecpar->codec_type != AVMEDIA_TYPE_AUDIO) return 0;
    AVCodecContext *codec = open_codec(film, stream, 1);
    if (!codec) return 0;
    empty(&film->audio);
    avcodec_free_context(&film->audio.codec);
    film->audio.codec = codec; film->audio.stream = stream;
    return 1;
}

int film_go(Film *film, int64_t to) {
    int64_t at = to + start_of(film);
    if (avformat_seek_file(film->format, -1, INT64_MIN, at, at, 0) < 0 &&
        av_seek_frame(film->format, -1, at, AVSEEK_FLAG_BACKWARD) < 0) return 0;
    empty(&film->video); empty(&film->audio);
    avcodec_flush_buffers(film->video.codec);
    if (film->audio.codec) avcodec_flush_buffers(film->audio.codec);
    for (int at_word = 0; at_word < film->word_count; at_word++) {
        Words *words = &film->words[at_word];
        avcodec_flush_buffers(words->codec);
        if (words->has_picture) avsubtitle_free(&words->picture);
        words->has_picture = 0;
        /* As falas daqui em diante chegam de novo. */
        if (words->track) ass_flush_events(words->track);
        words->lines = 0;
    }
    swr_free(&film->mix);
    film->has_ended = 0; film->skip = to;
    return 1;
}

static void blend(uint8_t *to, unsigned blue, unsigned green, unsigned red, unsigned amount) {
    to[0] = (uint8_t)((to[0] * (255 - amount) + blue * amount + 127) / 255);
    to[1] = (uint8_t)((to[1] * (255 - amount) + green * amount + 127) / 255);
    to[2] = (uint8_t)((to[2] * (255 - amount) + red * amount + 127) / 255);
}

static void write_words(Film *film, int64_t at) {
    if (film->word < 0) return;
    Words *words = &film->words[film->word];
    uint8_t *picture = film->shown->data[0];
    int line = film->shown->linesize[0];
    if (words->track) {
        if (!film->painter) return;
        for (ASS_Image *it = ass_render_frame(film->painter, words->track, at / 1000, NULL); it; it = it->next) {
            unsigned red = it->color >> 24, green = it->color >> 16 & 255, blue = it->color >> 8 & 255;
            unsigned whole = 255 - (it->color & 255);
            if (it->dst_x < 0 || it->dst_y < 0 || it->dst_x + it->w > film->width || it->dst_y + it->h > film->height) continue;
            for (int y = 0; y < it->h; y++) {
                const uint8_t *from = it->bitmap + (size_t)y * it->stride;
                uint8_t *to = picture + (size_t)(it->dst_y + y) * line + (size_t)it->dst_x * 4;
                for (int x = 0; x < it->w; x++, to += 4)
                    if (from[x]) blend(to, blue, green, red, (from[x] * whole + 127) / 255);
            }
        }
        return;
    }
    if (!words->has_picture || at < words->from || at >= words->until) return;
    int across = words->codec->width > 0 ? words->codec->width : film->storage_width;
    int down = words->codec->height > 0 ? words->codec->height : film->storage_height;
    for (unsigned one = 0; one < words->picture.num_rects; one++) {
        const AVSubtitleRect *it = words->picture.rects[one];
        if (it->type != SUBTITLE_BITMAP || !it->data[0] || !it->data[1] || it->w <= 0 || it->h <= 0) continue;
        const uint32_t *colors = (const uint32_t *)it->data[1];
        int left = (int)av_rescale(it->x, film->width, across), top = (int)av_rescale(it->y, film->height, down);
        int width = (int)av_rescale(it->w, film->width, across), height = (int)av_rescale(it->h, film->height, down);
        for (int y = FFMAX(0, -top); y < height && top + y < film->height; y++) {
            const uint8_t *from = it->data[0] + (size_t)((int64_t)y * it->h / height) * it->linesize[0];
            for (int x = FFMAX(0, -left); x < width && left + x < film->width; x++) {
                uint8_t color = from[(int64_t)x * it->w / width];
                if (color >= it->nb_colors) continue;
                uint32_t is = colors[color];
                blend(picture + (size_t)(top + y) * line + (size_t)(left + x) * 4, is & 255, is >> 8 & 255, is >> 16 & 255, is >> 24);
            }
        }
    }
}

/* Junta as linhas, já para o lado certo. */
static void turn(Film *film) {
    int width = film->width, height = film->height, line = film->shown->linesize[0];
    const uint8_t *from = film->shown->data[0];
    uint32_t *to = (uint32_t *)film->turned;
    if (film->turn == 0) {
        for (int y = 0; y < height; y++) memcpy(to + (size_t)y * width, from + (size_t)y * line, (size_t)width * 4);
        return;
    }
    for (int y = 0; y < height; y++) {
        const uint32_t *row = (const uint32_t *)(from + (size_t)y * line);
        for (int x = 0; x < width; x++) {
            size_t at = film->turn == 1 ? (size_t)x * height + (height - 1 - y)
                : film->turn == 2 ? (size_t)(height - 1 - y) * width + (width - 1 - x)
                : (size_t)(width - 1 - x) * height + y;
            to[at] = row[x];
        }
    }
}

/* O próximo quadro. Zero quando acabou, menos um quando não dá. */
int film_picture(Film *film, Piece *piece) {
    for (;;) {
        if (!decode(film, &film->video)) return 0;
        AVFrame *frame = film->frame;
        int64_t at = time_of(film, film->video.stream, frame->best_effort_timestamp);
        int64_t lasts = av_rescale_q(frame->duration, film->format->streams[film->video.stream]->time_base, MICRO);
        if (at == AV_NOPTS_VALUE) at = 0;
        /* Entre a imagem completa anterior e o ponto escolhido, só decodifica. */
        if (at + FFMAX(lasts, 1000) <= film->skip) { av_frame_unref(frame); continue; }
        if ((int64_t)frame->width * frame->height > MOST_POINTS) return -1;
        if (frame->colorspace == AVCOL_SPC_UNSPECIFIED || frame->colorspace == AVCOL_SPC_RESERVED)
            frame->colorspace = frame->height >= 720 ? AVCOL_SPC_BT709 : AVCOL_SPC_SMPTE170M;
        /* Só a matriz interessa: o resto pediria uma conversão de cor que o monitor já espera pronta. */
        frame->color_primaries = film->shown->color_primaries = AVCOL_PRI_BT709;
        frame->color_trc = film->shown->color_trc = AVCOL_TRC_BT709;
        int done = sws_scale_frame(film->scale, film->shown, frame);
        av_frame_unref(frame);
        if (done < 0) return -1;
        write_words(film, at);
        turn(film);
        piece->at = at < 0 ? 0 : at;
        piece->width = film->turn % 2 ? film->height : film->width;
        piece->height = film->turn % 2 ? film->width : film->height;
        piece->data = film->turned;
        piece->len = film->width * film->height * 4;
        return 1;
    }
}

/* O próximo pedaço de som, em dois canais de 48 kHz. */
int film_sound(Film *film, Piece *piece) {
    if (!film->audio.codec) return 0;
    for (;;) {
        if (!decode(film, &film->audio)) return 0;
        AVFrame *frame = film->frame;
        int64_t at = time_of(film, film->audio.stream, frame->best_effort_timestamp);
        if (at == AV_NOPTS_VALUE || frame->sample_rate <= 0 || frame->nb_samples <= 0) { av_frame_unref(frame); continue; }
        if (!film->mix || film->mix_rate != frame->sample_rate || film->mix_format != frame->format ||
            av_channel_layout_compare(&film->layout, &frame->ch_layout)) {
            AVChannelLayout two = AV_CHANNEL_LAYOUT_STEREO;
            swr_free(&film->mix);
            if (av_channel_layout_copy(&film->layout, &frame->ch_layout) < 0 ||
                swr_alloc_set_opts2(&film->mix, &two, AV_SAMPLE_FMT_FLT, RATE, &frame->ch_layout, frame->format,
                                    frame->sample_rate, 0, NULL) < 0 || swr_init(film->mix) < 0) {
                swr_free(&film->mix); av_frame_unref(frame); return -1;
            }
            film->mix_rate = frame->sample_rate; film->mix_format = frame->format;
        }
        int room = swr_get_out_samples(film->mix, frame->nb_samples);
        if (room <= 0 || room > RATE * 8) { av_frame_unref(frame); return -1; }
        if (room > film->sound_room) {
            float *more = realloc(film->sound, (size_t)room * 8);
            if (!more) { av_frame_unref(frame); return -1; }
            film->sound = more; film->sound_room = room;
        }
        uint8_t *to = (uint8_t *)film->sound;
        int made = swr_convert(film->mix, &to, room, (const uint8_t **)frame->extended_data, frame->nb_samples);
        av_frame_unref(frame);
        if (made < 0) return -1;
        if (!made) continue;
        piece->at = at < 0 ? 0 : at; piece->width = piece->height = 0;
        piece->data = (const uint8_t *)film->sound; piece->len = made * 8;
        return 1;
    }
}
