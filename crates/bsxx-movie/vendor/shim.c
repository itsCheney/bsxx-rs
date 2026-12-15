/* Builds pl_mpeg and wraps what the Rust side needs. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#define PL_MPEG_IMPLEMENTATION
#include "pl_mpeg.h"

#include <stdlib.h>

typedef struct {
    plm_t *plm;
    plm_frame_t *pending;
} bsxx_mpeg;

/* `bytes` must stay valid until bsxx_mpeg_close. kind: 1 video, 2 audio. */
bsxx_mpeg *bsxx_mpeg_open(const uint8_t *bytes, size_t len, int kind) {
    bsxx_mpeg *m = calloc(1, sizeof(bsxx_mpeg));
    if (!m) return NULL;
    m->plm = plm_create_with_memory((uint8_t *)bytes, len, 0);
    if (!m->plm) { free(m); return NULL; }
    if (!plm_has_headers(m->plm)) { plm_destroy(m->plm); free(m); return NULL; }
    plm_set_video_enabled(m->plm, kind == 1);
    plm_set_audio_enabled(m->plm, kind == 2);
    plm_set_loop(m->plm, 0);
    return m;
}

void bsxx_mpeg_close(bsxx_mpeg *m) {
    if (!m) return;
    plm_destroy(m->plm);
    free(m);
}

int bsxx_mpeg_width(bsxx_mpeg *m) { return plm_get_width(m->plm); }
int bsxx_mpeg_height(bsxx_mpeg *m) { return plm_get_height(m->plm); }
double bsxx_mpeg_framerate(bsxx_mpeg *m) { return plm_get_framerate(m->plm); }
int bsxx_mpeg_samplerate(bsxx_mpeg *m) { return plm_get_samplerate(m->plm); }
int bsxx_mpeg_video_streams(bsxx_mpeg *m) { return plm_get_num_video_streams(m->plm); }
int bsxx_mpeg_audio_streams(bsxx_mpeg *m) { return plm_get_num_audio_streams(m->plm); }
double bsxx_mpeg_duration(bsxx_mpeg *m) { return plm_get_duration(m->plm); }

void bsxx_mpeg_rewind(bsxx_mpeg *m) {
    m->pending = NULL;
    plm_rewind(m->plm);
}

/* Decodes every frame due at `t` seconds; the last one goes to `rgba`
 * (width * height * 4 bytes). Bit 0 of the result: rgba was written. Bit 1:
 * the stream has no more frames. */
int bsxx_mpeg_video_to(bsxx_mpeg *m, double t, uint8_t *rgba) {
    int out = 0;
    for (;;) {
        if (!m->pending) {
            m->pending = plm_decode_video(m->plm);
            if (!m->pending) { out |= 2; break; }
        }
        if (m->pending->time > t) break;
        plm_frame_to_rgba(m->pending, rgba, (int)m->pending->width * 4);
        out |= 1;
        m->pending = NULL;
    }
    if (out & 1) {
        size_t n = (size_t)plm_get_width(m->plm) * (size_t)plm_get_height(m->plm);
        for (size_t i = 0; i < n; i++) rgba[i * 4 + 3] = 255;
    }
    return out;
}

/* One audio frame of up to 1152 stereo float pairs into `out` (2304 floats).
 * Returns the number of pairs, 0 at the end. */
int bsxx_mpeg_audio_next(bsxx_mpeg *m, float *out) {
    plm_samples_t *s = plm_decode_audio(m->plm);
    if (!s) return 0;
    for (unsigned i = 0; i < s->count * 2; i++) out[i] = s->interleaved[i];
    return (int)s->count;
}
