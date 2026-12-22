/* The whole surface of the wasm module. Input is interleaved f32 in [-1, 1]; mono has one value per frame. */
#include <stdlib.h>
#include "lame.h"

static void quiet(const char *format, va_list ap) { (void)format; (void)ap; }

lame_global_flags *enc_new(int rate, int channels, int kbps) {
    if (channels != 1 && channels != 2) return NULL;
    lame_global_flags *g = lame_init();
    if (!g) return NULL;
    lame_set_errorf(g, quiet);
    lame_set_debugf(g, quiet);
    lame_set_msgf(g, quiet);
    lame_set_in_samplerate(g, rate);
    lame_set_out_samplerate(g, rate); /* the caller resamples; LAME must not on its own */
    lame_set_num_channels(g, channels);
    lame_set_mode(g, channels == 1 ? MONO : JOINT_STEREO);
    lame_set_brate(g, kbps);
    lame_set_VBR(g, vbr_off);
    lame_set_quality(g, 3);
    if (lame_init_params(g) < 0 || lame_get_out_samplerate(g) != rate) {
        lame_close(g);
        return NULL;
    }
    return g;
}

int enc_encode(lame_global_flags *g, const float *pcm, int frames, unsigned char *out, int cap) {
    if (lame_get_num_channels(g) == 1)
        return lame_encode_buffer_ieee_float(g, pcm, pcm, frames, out, cap);
    return lame_encode_buffer_interleaved_ieee_float(g, pcm, frames, out, cap);
}

int enc_flush(lame_global_flags *g, unsigned char *out, int cap) { return lame_encode_flush(g, out, cap); }

/* The Info frame to write over the start of the file once everything is encoded. */
int enc_tag(lame_global_flags *g, unsigned char *out, int cap) { return (int)lame_get_lametag_frame(g, out, (size_t)cap); }

void enc_free(lame_global_flags *g) { lame_close(g); }
