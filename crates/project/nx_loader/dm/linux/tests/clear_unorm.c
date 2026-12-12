// INPUT: The old libm calculation and float inputs bracketing every half-code.
// OUTPUT: Exact sRGB, linear and alpha clear bytes, including clamped inputs.
// POS: CPU-only comparison against the system's default pow symbol.
#include "../../gfx/nvn/nvn_vk_clear.h"
#include <stdio.h>
#include <stdlib.h>

static unsigned checks;

static void compare(double v) {
    double linear = fmax(0, fmin(1, v));
    double rgb = linear <= 0.0031308 ? 12.92 * linear : 1.055 * pow(linear, 1.0 / 2.4) - 0.055;
    for (int srgb = 0; srgb < 2; ++srgb) {
        uint8_t expected = (uint8_t)floor((srgb ? rgb : linear) * 255 + 0.5);
        uint8_t actual = nvn_clear_unorm8(v, srgb);
        if (expected != actual) {
            fprintf(stderr, "clear v=%.17g srgb=%d expected=%u actual=%u\n", v, srgb, expected, actual);
            exit(1);
        }
        ++checks;
    }
}

static void neighbors(float v) {
    compare(nextafterf(v, -INFINITY));
    compare(v);
    compare(nextafterf(v, INFINITY));
}

int main(void) {
    compare(-1); compare(0); compare(1); compare(UINT32_MAX);
    neighbors(0.0031308f);
    for (int i = 0; i < 255; ++i) {
        double half = (i + 0.5) / 255;
        neighbors((float)half);
        neighbors((float)(half <= 0.04045 ? half / 12.92 : pow((half + 0.055) / 1.055, 2.4)));
    }
    for (unsigned i = 0; i <= 65535; ++i) compare((float)i / 65535.0f);
    printf("CLEAR_UNORM_OK thresholds=255 checks=%u\n", checks);
    return 0;
}
