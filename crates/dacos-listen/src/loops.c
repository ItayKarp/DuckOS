/* The innermost loops of net.rs and sound.rs. Whoever calls them has checked
 * every length. */
#include <stdint.h>

/* 1x1 convolution, for `n` places, into four channels of `o`.
 * x: [n][in], w: [in][4], o: [n][stride]. Two places at a time, because the
 * weights are then read half as often. */
void listen_pointwise(const float *restrict x, int32_t n, int32_t in,
                      const float *restrict w, const float *restrict bias,
                      float *restrict o, int32_t stride) {
    int32_t p = 0;
    for (; p + 1 < n; p += 2) {
        const float *restrict x0 = x + p * in, *restrict x1 = x0 + in, *restrict q = w;
        float a0 = bias[0], a1 = bias[1], a2 = bias[2], a3 = bias[3];
        float b0 = a0, b1 = a1, b2 = a2, b3 = a3;
        for (int32_t k = 0; k < in; k++, q += 4) {
            float u = x0[k], v = x1[k];
            float w0 = q[0], w1 = q[1], w2 = q[2], w3 = q[3];
            a0 += u * w0; a1 += u * w1; a2 += u * w2; a3 += u * w3;
            b0 += v * w0; b1 += v * w1; b2 += v * w2; b3 += v * w3;
        }
        float *restrict y = o + p * stride;
        y[0] = a0; y[1] = a1; y[2] = a2; y[3] = a3;
        y += stride;
        y[0] = b0; y[1] = b1; y[2] = b2; y[3] = b3;
    }
    for (; p < n; p++) {
        const float *restrict x0 = x + p * in;
        for (int32_t j = 0; j < 4; j++) {
            float a = bias[j];
            for (int32_t k = 0; k < in; k++) a += x0[k] * w[k * 4 + j];
            o[p * stride + j] = a;
        }
    }
}

/* Each channel by itself, for one row of the result.
 * x: [K][row / c][c], with its edges already added, w: [K][K][c]. */
#define DEPTHWISE(NAME, K)                                                       \
    void NAME(const float *restrict x, int32_t row, int32_t c,                   \
              const float *restrict w, const float *restrict bias,               \
              int32_t step, int32_t n, float *restrict o) {                      \
        for (int32_t p = 0; p < n; p++) {                                        \
            const float *restrict q = x + p * step * c;                          \
            for (int32_t i = 0; i < c; i++) {                                    \
                float a = bias[i];                                               \
                for (int32_t dy = 0; dy < K; dy++) {                             \
                    const float *restrict r = q + dy * row + i;                  \
                    const float *restrict v = w + dy * K * c + i;                \
                    for (int32_t dx = 0; dx < K; dx++) a += r[dx * c] * v[dx * c]; \
                }                                                                \
                o[p * c + i] = a;                                                \
            }                                                                    \
        }                                                                        \
    }
DEPTHWISE(listen_depthwise3, 3)
DEPTHWISE(listen_depthwise5, 5)

/* x * sigmoid(x), read off a table of 1024 steps from -8 to 8. */
void listen_swish(float *restrict x, int32_t n, const float *restrict table) {
    for (int32_t i = 0; i < n; i++) {
        float v = x[i];
        if (!(v > -8.0f)) {
            x[i] = 0.0f;
        } else if (v < 7.99f) {
            float at = (v + 8.0f) * 64.0f;
            int32_t k = (int32_t)at;
            x[i] = table[k] + (at - (float)k) * (table[k + 1] - table[k]);
        }
    }
}

/* Fast Fourier transform in place; n is a power of two. turn: cosine and sine
 * of the n / 2 first angles. */
void listen_fft(float *restrict re, float *restrict im, int32_t n,
                const float *restrict turn) {
    for (int32_t i = 1, j = 0; i < n; i++) {
        int32_t bit = n >> 1;
        for (; j & bit; bit >>= 1) j ^= bit;
        j ^= bit;
        if (i < j) {
            float t = re[i]; re[i] = re[j]; re[j] = t;
            t = im[i]; im[i] = im[j]; im[j] = t;
        }
    }
    for (int32_t length = 2; length <= n; length <<= 1) {
        int32_t half = length >> 1, each = n / length;
        for (int32_t i = 0; i < n; i += length) {
            for (int32_t k = 0; k < half; k++) {
                float c = turn[2 * k * each], s = turn[2 * k * each + 1];
                float *a = re + i + k, *b = im + i + k;
                float x = a[half] * c - b[half] * s, y = a[half] * s + b[half] * c;
                a[half] = a[0] - x; b[half] = b[0] - y;
                a[0] += x; b[0] += y;
            }
        }
    }
}

float listen_dot(const float *restrict a, const float *restrict b, int32_t n) {
    float s0 = 0, s1 = 0, s2 = 0, s3 = 0;
    int32_t i = 0;
    for (; i + 3 < n; i += 4) {
        s0 += a[i] * b[i]; s1 += a[i + 1] * b[i + 1];
        s2 += a[i + 2] * b[i + 2]; s3 += a[i + 3] * b[i + 3];
    }
    for (; i < n; i++) s0 += a[i] * b[i];
    return s0 + s1 + s2 + s3;
}
