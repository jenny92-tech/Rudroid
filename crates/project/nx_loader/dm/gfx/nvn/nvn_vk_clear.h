// INPUT: One constant NVN clear channel and the RGB transfer function.
// OUTPUT: The byte replicated into an unorm8 staging image.
// POS: Shared Vulkan clear conversion, independent of the selected GPU.
#pragma once
#include <math.h>
#include <stdint.h>

#if defined(DM_LINUX_HOST) && defined(__aarch64__) && defined(__GLIBC__)
/* The ARM64 GNU sysroot defaults to pow@@GLIBC_2.29. Select its original
 * double-precision ABI for this one import so older handhelds can start.
 * Keep the ordinary symbol on other ABIs and in the comparison fixture. */
extern double nvn_clear_pow(double, double);
__asm__(".symver nvn_clear_pow,pow@GLIBC_2.17");
#else
static inline double nvn_clear_pow(double x, double y) { return pow(x, y); }
#endif

static inline uint8_t nvn_clear_unorm8(double value, int srgb) {
    value = fmax(0, fmin(1, value));
    if (srgb)
        value = value <= 0.0031308 ? 12.92 * value : 1.055 * nvn_clear_pow(value, 1.0 / 2.4) - 0.055;
    return (uint8_t)floor(value * 255 + 0.5);
}
