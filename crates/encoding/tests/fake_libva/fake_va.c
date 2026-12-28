/* A libva without a card, for tests/vaapi_calls.rs: it keeps what it is
 * given, checks the order of the calls against the real headers' types, and
 * gives back the headers it received as the encoded picture. */
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <va/va.h>
#include <va/va_drm.h>

#define MOST 4096

enum kind { NONE, CONFIG, CONTEXT, SURFACE, BUFFER, IMAGE };

struct object {
    enum kind kind;
    VABufferType type;
    unsigned size;
    unsigned char *data;
    int in_flight;               /* surface: given to the encoder, not waited for */
    VABufferID coded;            /* surface: where its stream goes */
    unsigned char *stream;       /* coded buffer */
    unsigned stream_size;
    VACodedBufferSegment segments[2];
};

static struct object objects[MOST];
static unsigned count = 1;
static char log_text[1 << 20];
static char errors[1 << 16];
static int initialized;

/* What the driver is, set by the test. */
static char vendor[128] = "Intel iHD driver for a test";
static unsigned packed_headers, rate_controls, quality_levels;
static int derives, encodes, starts, status_bits, fail_at, pictures;

/* The picture being described. */
static VASurfaceID current = VA_INVALID_ID;
static unsigned char stream[1 << 16];
static unsigned stream_size;
static VASurfaceID last_reconstructed = VA_INVALID_ID;

static void put(char *to, size_t size, const char *format, ...) {
    size_t used = strlen(to);
    va_list arguments;
    va_start(arguments, format);
    vsnprintf(to + used, size - used, format, arguments);
    va_end(arguments);
}
#define LOG(...) put(log_text, sizeof log_text, __VA_ARGS__)
#define WRONG(...) put(errors, sizeof errors, __VA_ARGS__)
#define CHECK(what) do { if (!(what)) WRONG("%s:%d: %s\n", __func__, __LINE__, #what); } while (0)

void fake_set(const char *name, unsigned packed, unsigned rates, unsigned levels, int derive,
              int encode, int start, int status, int fail) {
    snprintf(vendor, sizeof vendor, "%s", name);
    packed_headers = packed;
    rate_controls = rates;
    quality_levels = levels;
    derives = derive;
    encodes = encode;
    starts = start;
    status_bits = status;
    fail_at = fail;
}
const char *fake_log(void) { return log_text; }
const char *fake_errors(void) { return errors; }
unsigned fake_live(void) {
    unsigned live = 0;
    for (unsigned i = 1; i < count; i++) live += objects[i].kind != NONE;
    return live + initialized;
}

static VAGenericID new_object(enum kind kind) {
    if (count == MOST) abort();
    memset(&objects[count], 0, sizeof objects[count]);
    objects[count].kind = kind;
    return count++;
}
static struct object *get(VAGenericID id, enum kind kind) {
    if (id == 0 || id >= count || objects[id].kind != kind) {
        WRONG("object %u is not of kind %d\n", id, kind);
        abort();
    }
    return &objects[id];
}
static void drop(VAGenericID id, enum kind kind) {
    struct object *object = get(id, kind);
    free(object->data);
    free(object->stream);
    object->kind = NONE;
}

VADisplay vaGetDisplayDRM(int fd) { CHECK(fd >= 0); return objects; }
VAMessageCallback vaSetErrorCallback(VADisplay d, VAMessageCallback c, void *u) { return NULL; }
VAMessageCallback vaSetInfoCallback(VADisplay d, VAMessageCallback c, void *u) { return NULL; }
VAStatus vaInitialize(VADisplay d, int *major, int *minor) {
    if (!starts) return VA_STATUS_ERROR_UNKNOWN;
    *major = 1; *minor = 17; initialized++;
    return VA_STATUS_SUCCESS;
}
VAStatus vaTerminate(VADisplay d) { if (starts) initialized--; return VA_STATUS_SUCCESS; }
const char *vaErrorStr(VAStatus s) { return s ? "a test's error" : "success"; }
const char *vaQueryVendorString(VADisplay d) { return vendor; }
int vaMaxNumProfiles(VADisplay d) { return 4; }
int vaMaxNumEntrypoints(VADisplay d) { return 2; }
int vaMaxNumImageFormats(VADisplay d) { return 2; }
VAStatus vaQueryConfigProfiles(VADisplay d, VAProfile *p, int *n) {
    p[0] = VAProfileH264Main; p[1] = VAProfileH264High; p[2] = VAProfileHEVCMain;
    *n = 3;
    return VA_STATUS_SUCCESS;
}
VAStatus vaQueryConfigEntrypoints(VADisplay d, VAProfile p, VAEntrypoint *e, int *n) {
    e[0] = VAEntrypointVLD; e[1] = VAEntrypointEncSlice;
    *n = encodes ? 2 : 1;
    return VA_STATUS_SUCCESS;
}
VAStatus vaGetConfigAttributes(VADisplay d, VAProfile p, VAEntrypoint e, VAConfigAttrib *a, int n) {
    for (int i = 0; i < n; i++) switch (a[i].type) {
        case VAConfigAttribRTFormat: a[i].value = VA_RT_FORMAT_YUV420; break;
        case VAConfigAttribRateControl: a[i].value = rate_controls; break;
        case VAConfigAttribEncPackedHeaders:
            a[i].value = packed_headers ? packed_headers : VA_ATTRIB_NOT_SUPPORTED; break;
        case VAConfigAttribEncMaxRefFrames: a[i].value = 1; break;
        case VAConfigAttribEncQualityRange: a[i].value = quality_levels; break;
        case VAConfigAttribPredictionDirection:
            a[i].value = VA_PREDICTION_DIRECTION_BI_NOT_EMPTY; break;
        default: a[i].value = VA_ATTRIB_NOT_SUPPORTED;
    }
    return VA_STATUS_SUCCESS;
}
VAStatus vaCreateConfig(VADisplay d, VAProfile p, VAEntrypoint e, VAConfigAttrib *a, int n,
                        VAConfigID *id) {
    CHECK(initialized);
    LOG("config profile=%d entry=%d", p, e);
    for (int i = 0; i < n; i++) LOG(" %d=%#x", a[i].type, a[i].value);
    LOG("\n");
    *id = new_object(CONFIG);
    return VA_STATUS_SUCCESS;
}
VAStatus vaDestroyConfig(VADisplay d, VAConfigID id) { drop(id, CONFIG); return 0; }
VAStatus vaCreateSurfaces(VADisplay d, unsigned format, unsigned w, unsigned h, VASurfaceID *ids,
                          unsigned n, VASurfaceAttrib *a, unsigned attributes) {
    CHECK(attributes == 1 && a->type == VASurfaceAttribPixelFormat);
    CHECK(a->value.type == VAGenericValueTypeInteger && a->value.value.i == VA_FOURCC_NV12);
    LOG("surfaces %ux%u n=%u\n", w, h, n);
    for (unsigned i = 0; i < n; i++) {
        ids[i] = new_object(SURFACE);
        objects[ids[i]].size = w | h << 16;
        objects[ids[i]].data = malloc(w * h * 3 / 2);
    }
    return VA_STATUS_SUCCESS;
}
VAStatus vaDestroySurfaces(VADisplay d, VASurfaceID *ids, int n) {
    for (int i = 0; i < n; i++) drop(ids[i], SURFACE);
    return VA_STATUS_SUCCESS;
}
VAStatus vaCreateContext(VADisplay d, VAConfigID c, int w, int h, int flag, VASurfaceID *s, int n,
                         VAContextID *id) {
    get(c, CONFIG);
    CHECK(flag == VA_PROGRESSIVE && w % 16 == 0 && h % 16 == 0);
    *id = new_object(CONTEXT);
    return VA_STATUS_SUCCESS;
}
VAStatus vaDestroyContext(VADisplay d, VAContextID id) { drop(id, CONTEXT); return 0; }
VAStatus vaCreateBuffer(VADisplay d, VAContextID c, VABufferType type, unsigned size, unsigned n,
                        void *data, VABufferID *id) {
    get(c, CONTEXT);
    CHECK(n == 1 && (data != NULL) == (type != VAEncCodedBufferType));
    *id = new_object(BUFFER);
    objects[*id].type = type;
    objects[*id].size = size;
    if (data) objects[*id].data = memcpy(malloc(size), data, size);
    return VA_STATUS_SUCCESS;
}
VAStatus vaDestroyBuffer(VADisplay d, VABufferID id) { drop(id, BUFFER); return 0; }

static void nv12(VAImage *image, unsigned w, unsigned h, VASurfaceID surface) {
    memset(image, 0, sizeof *image);
    image->image_id = new_object(IMAGE);
    image->buf = new_object(BUFFER);
    image->format.fourcc = VA_FOURCC_NV12;
    image->width = w; image->height = h;
    image->num_planes = 2;
    image->pitches[0] = image->pitches[1] = w;
    image->offsets[1] = w * h;
    image->data_size = w * h * 3 / 2;
    objects[image->buf].type = VAImageBufferType;
    objects[image->buf].coded = surface;
    if (!surface) objects[image->buf].data = malloc(image->data_size);
    objects[image->image_id].coded = image->buf;
}
VAStatus vaQueryImageFormats(VADisplay d, VAImageFormat *f, int *n) {
    memset(f, 0, 2 * sizeof *f);
    f[0].fourcc = VA_FOURCC_YV12; f[1].fourcc = VA_FOURCC_NV12;
    *n = 2;
    return VA_STATUS_SUCCESS;
}
VAStatus vaCreateImage(VADisplay d, VAImageFormat *f, int w, int h, VAImage *image) {
    CHECK(f->fourcc == VA_FOURCC_NV12);
    LOG("image %dx%d\n", w, h);
    nv12(image, w, h, 0);
    return VA_STATUS_SUCCESS;
}
VAStatus vaDeriveImage(VADisplay d, VASurfaceID id, VAImage *image) {
    struct object *surface = get(id, SURFACE);
    CHECK(!surface->in_flight);
    LOG("derive\n");
    if (!derives) return VA_STATUS_ERROR_OPERATION_FAILED;
    nv12(image, surface->size & 0xFFFF, surface->size >> 16, id);
    return VA_STATUS_SUCCESS;
}
VAStatus vaDestroyImage(VADisplay d, VAImageID id) {
    drop(get(id, IMAGE)->coded, BUFFER);
    drop(id, IMAGE);
    return VA_STATUS_SUCCESS;
}
VAStatus vaPutImage(VADisplay d, VASurfaceID id, VAImageID image, int sx, int sy, unsigned sw,
                    unsigned sh, int dx, int dy, unsigned dw, unsigned dh) {
    struct object *surface = get(id, SURFACE);
    CHECK(!surface->in_flight && !sx && !sy && !dx && !dy && sw == dw && sh == dh);
    CHECK((sw | sh << 16) == surface->size);
    memcpy(surface->data, get(get(image, IMAGE)->coded, BUFFER)->data, sw * sh * 3 / 2);
    return VA_STATUS_SUCCESS;
}
VAStatus vaMapBuffer(VADisplay d, VABufferID id, void **memory) {
    struct object *buffer = get(id, BUFFER);
    if (buffer->type == VAImageBufferType) {
        *memory = buffer->coded ? get(buffer->coded, SURFACE)->data : buffer->data;
        return VA_STATUS_SUCCESS;
    }
    CHECK(buffer->type == VAEncCodedBufferType && buffer->stream);
    /* In two pieces, as drivers may. */
    unsigned half = buffer->stream_size / 2;
    memset(buffer->segments, 0, sizeof buffer->segments);
    buffer->segments[0].size = half;
    buffer->segments[0].buf = buffer->stream;
    buffer->segments[0].status = status_bits;
    buffer->segments[0].next = &buffer->segments[1];
    buffer->segments[1].size = buffer->stream_size - half;
    buffer->segments[1].buf = buffer->stream + half;
    *memory = buffer->segments;
    return VA_STATUS_SUCCESS;
}
VAStatus vaUnmapBuffer(VADisplay d, VABufferID id) { get(id, BUFFER); return 0; }

VAStatus vaBeginPicture(VADisplay d, VAContextID c, VASurfaceID id) {
    get(c, CONTEXT);
    CHECK(current == VA_INVALID_ID && !get(id, SURFACE)->in_flight);
    current = id;
    stream_size = 0;
    unsigned char *luma = get(id, SURFACE)->data;
    LOG("picture luma=%u", luma[0]);
    return VA_STATUS_SUCCESS;
}

static void picture(VASurfaceID now, VASurfaceID before, int idr, VABufferID coded) {
    get(now, SURFACE);
    CHECK(now != current && now != before);
    if (!idr) { get(before, SURFACE); CHECK(before == last_reconstructed); }
    last_reconstructed = now;
    CHECK(get(coded, BUFFER)->type == VAEncCodedBufferType);
    for (unsigned i = 1; i < count; i++)
        CHECK(objects[i].kind != SURFACE || !objects[i].in_flight || objects[i].coded != coded);
    get(current, SURFACE)->coded = coded;
}

static void misc(const VAEncMiscParameterBuffer *buffer, unsigned size) {
    const void *data = buffer->data;
    size -= sizeof *buffer;
    if (buffer->type == VAEncMiscParameterTypeRateControl) {
        const VAEncMiscParameterRateControl *rate = data;
        CHECK(size == sizeof *rate);
        CHECK(rate->rc_flags.bits.disable_frame_skip && rate->rc_flags.bits.disable_bit_stuffing);
        LOG(" rate(%u,%u%%,q%u,reset%u)", rate->bits_per_second, rate->target_percentage,
            rate->ICQ_quality_factor, rate->rc_flags.bits.reset);
    } else if (buffer->type == VAEncMiscParameterTypeHRD) {
        const VAEncMiscParameterHRD *hrd = data;
        CHECK(size == sizeof *hrd && hrd->initial_buffer_fullness < hrd->buffer_size);
        LOG(" hrd(%u)", hrd->buffer_size);
    } else if (buffer->type == VAEncMiscParameterTypeFrameRate) {
        const VAEncMiscParameterFrameRate *fps = data;
        CHECK(size == sizeof *fps);
        LOG(" fps(%u/%u)", fps->framerate & 0xFFFF, fps->framerate >> 16);
    } else if (buffer->type == VAEncMiscParameterTypeQualityLevel) {
        const VAEncMiscParameterBufferQualityLevel *level = data;
        CHECK(size == sizeof *level);
        LOG(" level(%u)", level->quality_level);
    } else {
        WRONG("misc %d\n", buffer->type);
    }
}

static void describe(const struct object *buffer, int hevc) {
    static VAEncPackedHeaderParameterBuffer header;
    const void *data = buffer->data;
    switch (buffer->type) {
    case VAEncSequenceParameterBufferType:
        if (hevc) {
            const VAEncSequenceParameterBufferHEVC *seq = data;
            LOG(" seq(%ux%u)", seq->pic_width_in_luma_samples, seq->pic_height_in_luma_samples);
        } else {
            const VAEncSequenceParameterBufferH264 *seq = data;
            CHECK(seq->max_num_ref_frames == 1 && seq->ip_period == 1);
            CHECK(seq->seq_fields.bits.frame_mbs_only_flag);
            LOG(" seq(%ux%u,crop%u,%u,level%u)", seq->picture_width_in_mbs,
                seq->picture_height_in_mbs, seq->frame_crop_right_offset,
                seq->frame_crop_bottom_offset, seq->level_idc);
        }
        break;
    case VAEncPictureParameterBufferType:
        if (hevc) {
            const VAEncPictureParameterBufferHEVC *pic = data;
            int idr = pic->pic_fields.bits.idr_pic_flag;
            picture(pic->decoded_curr_pic.picture_id, pic->reference_frames[0].picture_id, idr,
                    pic->coded_buf);
            for (int i = idr ? 0 : 1; i < 15; i++)
                CHECK(pic->reference_frames[i].picture_id == VA_INVALID_ID);
            CHECK(pic->pic_fields.bits.coding_type == (idr ? 1 : 2));
            CHECK(pic->nal_unit_type == (idr ? 19 : 1));
            LOG(" pic(%s,poc%d,qp%u)", idr ? "I" : "P", pic->decoded_curr_pic.pic_order_cnt,
                pic->pic_init_qp);
        } else {
            const VAEncPictureParameterBufferH264 *pic = data;
            int idr = pic->pic_fields.bits.idr_pic_flag;
            picture(pic->CurrPic.picture_id, pic->ReferenceFrames[0].picture_id, idr,
                    pic->coded_buf);
            for (int i = idr ? 0 : 1; i < 16; i++)
                CHECK(pic->ReferenceFrames[i].picture_id == VA_INVALID_ID);
            CHECK(pic->pic_fields.bits.reference_pic_flag);
            if (!idr) {
                CHECK(pic->ReferenceFrames[0].flags == VA_PICTURE_H264_SHORT_TERM_REFERENCE);
                CHECK(pic->ReferenceFrames[0].TopFieldOrderCnt + 2
                      == pic->CurrPic.TopFieldOrderCnt);
            }
            LOG(" pic(%s,num%u,poc%d,qp%u)", idr ? "I" : "P", pic->frame_num,
                pic->CurrPic.TopFieldOrderCnt, pic->pic_init_qp);
        }
        break;
    case VAEncSliceParameterBufferType:
        if (hevc) {
            const VAEncSliceParameterBufferHEVC *slice = data;
            CHECK(slice->slice_fields.bits.last_slice_of_pic_flag);
            if (slice->slice_type == 0)
                CHECK(slice->ref_pic_list1[0].picture_id == slice->ref_pic_list0[0].picture_id);
            LOG(" slice(%u,n%u,qp%+d)", slice->slice_type, slice->num_ctu_in_slice,
                slice->slice_qp_delta);
        } else {
            const VAEncSliceParameterBufferH264 *slice = data;
            for (int i = slice->slice_type == 2 ? 0 : 1; i < 32; i++)
                CHECK(slice->RefPicList0[i].picture_id == VA_INVALID_ID);
            LOG(" slice(%u,n%u,qp%+d)", slice->slice_type, slice->num_macroblocks,
                slice->slice_qp_delta);
        }
        break;
    case VAEncMiscParameterBufferType: misc(data, buffer->size); break;
    case VAEncPackedHeaderParameterBufferType:
        CHECK(buffer->size == sizeof header);
        memcpy(&header, data, sizeof header);
        CHECK(header.has_emulation_bytes);
        break;
    case VAEncPackedHeaderDataBufferType: {
        CHECK(buffer->size == (header.bit_length + 7) / 8);
        CHECK(packed_headers & 1u << (header.type - 1));
        LOG(" packed(%u)", header.type);
        memcpy(stream + stream_size, data, buffer->size);
        stream_size += buffer->size;
        break;
    }
    default: WRONG("buffer type %d\n", buffer->type);
    }
}

VAStatus vaRenderPicture(VADisplay d, VAContextID c, VABufferID *ids, int n) {
    get(c, CONTEXT);
    CHECK(current != VA_INVALID_ID);
    int hevc = 0;
    for (int i = 0; i < n; i++)
        if (get(ids[i], BUFFER)->type == VAEncPictureParameterBufferType)
            hevc = objects[ids[i]].size == sizeof(VAEncPictureParameterBufferHEVC);
    for (int i = 0; i < n; i++) describe(get(ids[i], BUFFER), hevc);
    if (!(packed_headers & VA_ENC_PACKED_HEADER_SLICE)) {
        /* A driver that writes its own slice header. */
        static const unsigned char own[] = {0, 0, 0, 1, 0x65, 0x88};
        memcpy(stream + stream_size, own, sizeof own);
        stream_size += sizeof own;
    }
    /* Slice data nothing decodes, without start codes. */
    memset(stream + stream_size, 0x5A, 64);
    stream_size += 64;
    return VA_STATUS_SUCCESS;
}
VAStatus vaEndPicture(VADisplay d, VAContextID c) {
    struct object *surface = get(current, SURFACE);
    struct object *coded = get(surface->coded, BUFFER);
    current = VA_INVALID_ID;
    LOG("\n");
    if (++pictures == fail_at) return VA_STATUS_ERROR_HW_BUSY;
    free(coded->stream);
    coded->stream = memcpy(malloc(stream_size), stream, stream_size);
    coded->stream_size = stream_size;
    surface->in_flight = 1;
    return VA_STATUS_SUCCESS;
}
VAStatus vaSyncSurface(VADisplay d, VASurfaceID id) {
    get(id, SURFACE)->in_flight = 0;
    return VA_STATUS_SUCCESS;
}
VAStatus vaQuerySurfaceStatus(VADisplay d, VASurfaceID id, VASurfaceStatus *status) {
    *status = get(id, SURFACE)->in_flight ? VASurfaceRendering : VASurfaceReady;
    return VA_STATUS_SUCCESS;
}
