/* CPU validation renderer: orthographic, per-pixel UV/BC7 alpha, depth test.
 * Called by preview_lods.py; no expanded PointInstancer geometry is retained. */
#include <math.h>
#include <stdint.h>
#include <stddef.h>

void forest_preview(const float *v, const uint32_t *idx, size_t count,
                    const float *transforms, size_t instances,
                    const float *camera, int size, uint8_t *rgb, float *depth,
                    const uint8_t *texture, int tw, int th,
                    const float *factor, float cutoff) {
    for (size_t inst = 0; inst < instances; ++inst) {
        const float *m = transforms + inst * 16;
        for (size_t tri = 0; tri < count; tri += 3) {
            float x[3], y[3], z[3], u[3], w[3];
            for (int k = 0; k < 3; ++k) {
                const float *p = v + idx[tri+k] * 5;
                float point[3];
                for (int a = 0; a < 3; ++a)
                    point[a] = p[0]*m[a] + p[1]*m[4+a] + p[2]*m[8+a] + m[12+a] - camera[a];
                x[k] = camera[12]; y[k] = camera[13]; z[k] = 0;
                for (int a = 0; a < 3; ++a) {
                    x[k] += point[a]*camera[3+a]*camera[15];
                    y[k] -= point[a]*camera[6+a]*camera[15];
                    z[k] += point[a]*camera[9+a];
                }
                u[k] = p[3]; w[k] = p[4];
            }
            float den = (y[1]-y[2])*(x[0]-x[2]) + (x[2]-x[1])*(y[0]-y[2]);
            if (fabsf(den) < 1e-12f) continue;
            int x0 = (int)fmaxf(0, floorf(fminf(x[0], fminf(x[1], x[2]))));
            int x1 = (int)fminf(size-1, ceilf(fmaxf(x[0], fmaxf(x[1], x[2]))));
            int y0 = (int)fmaxf(24, floorf(fminf(y[0], fminf(y[1], y[2]))));
            int y1 = (int)fminf(size-1, ceilf(fmaxf(y[0], fmaxf(y[1], y[2]))));
            for (int py = y0; py <= y1; ++py) for (int px = x0; px <= x1; ++px) {
                float a = ((y[1]-y[2])*(px+0.5f-x[2]) + (x[2]-x[1])*(py+0.5f-y[2])) / den;
                float b = ((y[2]-y[0])*(px+0.5f-x[2]) + (x[0]-x[2])*(py+0.5f-y[2])) / den;
                float c = 1-a-b;
                if (a < 0 || b < 0 || c < 0) continue;
                float d = a*z[0]+b*z[1]+c*z[2];
                size_t pixel = (size_t)py*size + px;
                if (d <= depth[pixel]) continue;
                float tu = a*u[0]+b*u[1]+c*u[2]; tu -= floorf(tu);
                float tv = a*w[0]+b*w[1]+c*w[2]; tv -= floorf(tv);
                int tx = (int)fminf(tw-1, floorf(tu*tw));
                int ty = (int)fminf(th-1, floorf((1-tv)*th));
                const uint8_t *texel = texture + ((size_t)ty*tw+tx)*4;
                if (texel[3]/255.0f*factor[3] < cutoff) continue;
                depth[pixel] = d;
                for (int channel = 0; channel < 3; ++channel)
                    rgb[pixel*3+channel] = (uint8_t)fminf(255, fmaxf(0, texel[channel]*factor[channel]));
            }
        }
    }
}
