/* INPUT: Synthetic Vulkan dispatch with per-format bits and image limits.
 * OUTPUT: CPU fallback vs raw block selection in the actual NVN backend.
 * POS: Linux host regression. Never creates a window or opens an ICD. */
#include "../../gfx/nvn/nvn_vk.c"

static VkFormatFeatureFlags optimal;
static VkFormat requested;
static VkResult result;
static VkImageFormatProperties limits;
static unsigned checks, queries, images;
#define REQUIRE(test) do { ++checks; if (!(test)) { \
    fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #test); exit(1); \
} } while (0)

static void VKAPI_CALL fake_features(VkPhysicalDevice device, VkFormat format, VkFormatProperties *out) {
    REQUIRE(device == G.physical);
    ++queries;
    requested = format;
    /* All bits on linear tiling must not compensate for a missing optimal bit. */
    *out = (VkFormatProperties){.linearTilingFeatures = UINT32_MAX, .optimalTilingFeatures = optimal};
}

static VkResult VKAPI_CALL fake_limits(VkPhysicalDevice device, VkFormat format, VkImageType type,
        VkImageTiling tiling, VkImageUsageFlags usage, VkImageCreateFlags flags, VkImageFormatProperties *out) {
    REQUIRE(device == G.physical && format == requested);
    REQUIRE(type == VK_IMAGE_TYPE_2D && tiling == VK_IMAGE_TILING_OPTIMAL && flags == 0);
    REQUIRE(usage == (VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_SAMPLED_BIT));
    ++images;
    *out = limits;
    return result;
}

static void set_features(VkFormatFeatureFlags flags) {
    memset(G.format_known, 0, sizeof(G.format_known));
    queries = images = 0;
    optimal = flags;
    requested = VK_FORMAT_UNDEFINED;
}

int main(void) {
    dm_vkGetPhysicalDeviceFormatProperties = fake_features;
    dm_vkGetPhysicalDeviceImageFormatProperties = fake_limits;
    const VkFormatFeatureFlags required[] = {
        VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT, VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT,
        VK_FORMAT_FEATURE_TRANSFER_SRC_BIT, VK_FORMAT_FEATURE_TRANSFER_DST_BIT,
    };
    const VkFormatFeatureFlags all = required[0] | required[1] | required[2] | required[3];
    /* NVN order differs from the Vulkan enum, especially sRGB and BC6H. */
    const VkFormat expected[] = {
        VK_FORMAT_BC1_RGB_UNORM_BLOCK, VK_FORMAT_BC1_RGBA_UNORM_BLOCK, VK_FORMAT_BC2_UNORM_BLOCK,
        VK_FORMAT_BC3_UNORM_BLOCK, VK_FORMAT_BC1_RGB_SRGB_BLOCK, VK_FORMAT_BC1_RGBA_SRGB_BLOCK,
        VK_FORMAT_BC2_SRGB_BLOCK, VK_FORMAT_BC3_SRGB_BLOCK, VK_FORMAT_BC4_UNORM_BLOCK, VK_FORMAT_BC4_SNORM_BLOCK,
        VK_FORMAT_BC5_UNORM_BLOCK, VK_FORMAT_BC5_SNORM_BLOCK, VK_FORMAT_BC7_UNORM_BLOCK,
        VK_FORMAT_BC7_SRGB_BLOCK, VK_FORMAT_BC6H_SFLOAT_BLOCK, VK_FORMAT_BC6H_UFLOAT_BLOCK,
    };
    tex_t texture = {.d = {.target = NVN_TEXTURE_TARGET_2D, .depth = 1, .width = 17, .height = 9,
                           .levels = 5, .samples = 1}, .L = {.layers = 1}};
    limits = (VkImageFormatProperties){{17,9,1},5,1,VK_SAMPLE_COUNT_1_BIT,1000000};
    for (unsigned i = 0; i < 16; ++i) {
        texture.d.format = 0x41 + i;
        set_features(all);
        REQUIRE(texture_native_bc_format(&texture) == expected[i]);
        REQUIRE(requested == expected[i] && queries == 1 && images == 1);
        REQUIRE(texture_native_bc_format(&texture) == expected[i] && queries == 1);
        for (unsigned j = 0; j < 4; ++j) {
            set_features(all & ~required[j]);
            REQUIRE(texture_native_bc_format(&texture) == VK_FORMAT_UNDEFINED);
            REQUIRE(queries == 1 && images == 0);
        }
    }
    set_features(all);
    texture.d.format = NVN_FORMAT_RGB_DXT1;
#define FALLBACK(field, value) do { \
    tex_t other = texture; other.field = (value); \
    REQUIRE(texture_native_bc_format(&other) == VK_FORMAT_UNDEFINED); \
} while (0)
    FALLBACK(d.format, 0x40);
    FALLBACK(d.format, 0x51);
    FALLBACK(d.target, NVN_TEXTURE_TARGET_3D);
    FALLBACK(d.depth, 2);
    FALLBACK(L.layers, 2);
    FALLBACK(d.samples, 4);
    FALLBACK(d.flags, ~NVN_TEXTURE_FLAGS_MINIMAL_LAYOUT);
    REQUIRE(queries == 0 && images == 0);
    FALLBACK(d.width, 18);
    FALLBACK(d.height, 10);
    FALLBACK(d.levels, 6);
#undef FALLBACK
    result = VK_ERROR_FORMAT_NOT_SUPPORTED;
    REQUIRE(texture_native_bc_format(&texture) == VK_FORMAT_UNDEFINED);
    result = VK_SUCCESS;
    limits.sampleCounts = VK_SAMPLE_COUNT_2_BIT;
    REQUIRE(texture_native_bc_format(&texture) == VK_FORMAT_UNDEFINED);
    texture.d.flags = NVN_TEXTURE_FLAGS_MINIMAL_LAYOUT;
    limits.sampleCounts = VK_SAMPLE_COUNT_1_BIT;
    REQUIRE(texture_native_bc_format(&texture) == VK_FORMAT_BC1_RGB_UNORM_BLOCK);
    printf("NVN_BC_HOST_OK formats=16 checks=%u\n", checks);
    return 0;
}
