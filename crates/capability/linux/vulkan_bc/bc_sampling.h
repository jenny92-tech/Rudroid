// SPDX-License-Identifier: MIT
// Extracted from the NVN backend. See crates/project/nx_loader/LICENSE.
// INPUT: One physical device, optimal-tiling features and a BC mip chain.
// OUTPUT: Eligibility for sampled, single-layer 2D upload and raw transfers.
// POS: Vulkan clients and diagnostics. No loader, driver or guest policy.
#pragma once
#include <vulkan/vulkan.h>

#define RD_BC_SAMPLED_USAGE (VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT | \
                             VK_IMAGE_USAGE_TRANSFER_DST_BIT)

/* textureCompressionBC also promises other formats and blit support. The
 * caller needs only this format and this usage, with no mutable views. */
static inline int rd_bc_sampled_2d(VkPhysicalDevice physical,
        PFN_vkGetPhysicalDeviceImageFormatProperties query, VkFormat format,
        VkFormatFeatureFlags optimal, uint32_t width, uint32_t height, uint32_t levels) {
    const VkFormatFeatureFlags required = VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT |
        VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT |
        VK_FORMAT_FEATURE_TRANSFER_SRC_BIT | VK_FORMAT_FEATURE_TRANSFER_DST_BIT;
    if (!query || format < VK_FORMAT_BC1_RGB_UNORM_BLOCK || format > VK_FORMAT_BC7_SRGB_BLOCK ||
        (optimal & required) != required || !width || !height || !levels || levels > 32 ||
        ((width | height) >> (levels - 1)) == 0)
        return 0;

    VkImageFormatProperties limits = {0};
    if (query(physical, format, VK_IMAGE_TYPE_2D, VK_IMAGE_TILING_OPTIMAL,
              RD_BC_SAMPLED_USAGE, 0, &limits) != VK_SUCCESS ||
        width > limits.maxExtent.width || height > limits.maxExtent.height ||
        !limits.maxExtent.depth || !limits.maxArrayLayers || levels > limits.maxMipLevels ||
        !(limits.sampleCounts & VK_SAMPLE_COUNT_1_BIT))
        return 0;

    /* Even a partial edge or the last 1x1 mip occupies an entire 4x4 block.
     * Treat the payload as a lower bound. Alignment is still up to the ICD. */
    unsigned block_bytes = (format <= VK_FORMAT_BC1_RGBA_SRGB_BLOCK ||
                            format == VK_FORMAT_BC4_UNORM_BLOCK || format == VK_FORMAT_BC4_SNORM_BLOCK)
                            ? 8u : 16u;
    VkDeviceSize remaining = limits.maxResourceSize / block_bytes;
    for (uint32_t level = 0; level < levels; ++level) {
        VkDeviceSize blocks = (VkDeviceSize)(1 + (width - 1) / 4) * (1 + (height - 1) / 4);
        if (blocks > remaining) return 0;
        remaining -= blocks;
        if (width > 1) width >>= 1;
        if (height > 1) height >>= 1;
    }
    return 1;
}
