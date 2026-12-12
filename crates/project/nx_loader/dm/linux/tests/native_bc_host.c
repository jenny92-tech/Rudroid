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

/* A driver can admit a format and reject the exact image or view. Failed
 * outputs are deliberately non-null. Never publish or destroy those handles. */
enum FailureStep { CREATE, SIZE, TYPE, BIND, VIEW, NONE };
static enum FailureStep reject;
static VkResult rejection, decoded_rejection;
static unsigned attempts, live_images, live_memory, view_calls;

void dm_linux_memory_guard_allocation(uint64_t bytes, uint64_t live, unsigned kind) {
    REQUIRE(bytes == 4096 && live == 0 && kind == DM_VK_MEMORY_TEXTURE);
}
int dm_linux_memory_guard_optional(uint64_t bytes) { (void)bytes; return 1; }

static VkResult VKAPI_CALL create_image(VkDevice device, const VkImageCreateInfo *info,
        const VkAllocationCallbacks *allocator, VkImage *image) {
    REQUIRE(device == G.device && !allocator && !live_images && !live_memory);
    REQUIRE(info->format == (attempts ? VK_FORMAT_R8G8B8A8_SRGB : VK_FORMAT_BC3_SRGB_BLOCK));
    REQUIRE(info->usage == (attempts ? RD_BC_SAMPLED_USAGE | VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT :
                                        RD_BC_SAMPLED_USAGE));
    ++attempts;
    if (attempts > 1 && decoded_rejection) return decoded_rejection;
    if (attempts == 1 && reject == CREATE) {
        *image = (VkImage)(uintptr_t)99;
        return rejection;
    }
    *image = (VkImage)(uintptr_t)1;
    ++live_images;
    return VK_SUCCESS;
}
static void VKAPI_CALL requirements(VkDevice device, VkImage image, VkMemoryRequirements *out) {
    REQUIRE(device == G.device && live_images == 1 && image == (VkImage)(uintptr_t)1);
    *out = (VkMemoryRequirements){.size = attempts == 1 && reject == SIZE ? 0 : 4096,
        .alignment = 16, .memoryTypeBits = attempts == 1 && reject == TYPE ? 2u : 1u};
}
static VkResult VKAPI_CALL allocate_memory(VkDevice device, const VkMemoryAllocateInfo *info,
        const VkAllocationCallbacks *allocator, VkDeviceMemory *memory) {
    REQUIRE(device == G.device && !allocator && !live_memory && live_images == 1);
    REQUIRE(info->allocationSize == 4096 && info->memoryTypeIndex == 0);
    *memory = (VkDeviceMemory)(uintptr_t)2;
    ++live_memory;
    return VK_SUCCESS;
}
static VkResult VKAPI_CALL bind_image(VkDevice device, VkImage image, VkDeviceMemory memory, VkDeviceSize offset) {
    REQUIRE(device == G.device && !offset && live_memory == 1 && live_images == 1);
    REQUIRE(image == (VkImage)(uintptr_t)1 && memory == (VkDeviceMemory)(uintptr_t)2);
    return attempts == 1 && reject == BIND ? rejection : VK_SUCCESS;
}
static VkResult VKAPI_CALL create_view(VkDevice device, const VkImageViewCreateInfo *info,
        const VkAllocationCallbacks *allocator, VkImageView *view) {
    REQUIRE(device == G.device && !allocator && info->image == (VkImage)(uintptr_t)1);
    REQUIRE(info->format == (attempts == 1 ? VK_FORMAT_BC3_SRGB_BLOCK : VK_FORMAT_R8G8B8A8_SRGB));
    ++view_calls;
    if (attempts == 1 && reject == VIEW) {
        *view = (VkImageView)(uintptr_t)99;
        return rejection;
    }
    *view = (VkImageView)(uintptr_t)3;
    return VK_SUCCESS;
}
static void VKAPI_CALL destroy_image(VkDevice device, VkImage image, const VkAllocationCallbacks *allocator) {
    REQUIRE(device == G.device && !allocator && image == (VkImage)(uintptr_t)1 && live_images == 1);
    --live_images;
}
static void VKAPI_CALL free_memory(VkDevice device, VkDeviceMemory memory, const VkAllocationCallbacks *allocator) {
    REQUIRE(device == G.device && !allocator && memory == (VkDeviceMemory)(uintptr_t)2);
    REQUIRE(live_memory == 1 && !live_images);
    --live_memory;
}
static void check_allocation(enum FailureStep step, VkResult error, int retry) {
    reject = step;
    rejection = error;
    attempts = view_calls = 0;
    uint64_t before = G.native_bc_fallbacks;
    VTexture t = {.format = VK_FORMAT_BC3_SRGB_BLOCK, .width = 17, .height = 9, .depth = 1, .bpp = 16,
                  .source = {.d = {.target = NVN_TEXTURE_TARGET_2D, .levels = 5}, .L = {.layers = 1}}};
    VkResult status = texture_allocate_initial(&t, 71, 4);
    REQUIRE(attempts == (retry ? 2 : 1));
    REQUIRE(G.native_bc_fallbacks == before + retry);
    if (step == NONE || retry) {
        REQUIRE(status == VK_SUCCESS);
        REQUIRE(t.format == (retry ? VK_FORMAT_R8G8B8A8_SRGB : VK_FORMAT_BC3_SRGB_BLOCK));
        REQUIRE(t.bpp == (retry ? 4 : 16) && t.usage == t.allocation_key.usage);
        REQUIRE(t.format == t.allocation_key.format && t.view == (VkImageView)(uintptr_t)3);
        REQUIRE(t.allocation_size == 4096 && memory_stats.total_bytes == t.allocation_size);
        REQUIRE(view_calls == (step == VIEW ? 2 : 1));
        destroy_image(G.device, t.image, NULL);
        memory_release(t.memory, t.allocation_size, DM_VK_MEMORY_TEXTURE);
    } else {
        REQUIRE(status == error && !t.image && !t.memory && !t.view && !t.allocation_size);
    }
    REQUIRE(!live_images && !live_memory && !memory_stats.total_bytes);
    REQUIRE(!memory_stats.allocations[DM_VK_MEMORY_TEXTURE]);
}

/* Exercise the production upload function, including Tegra layout and CPU
 * decoding. Count bytes sent to Vulkan, never infer frame time from them. */
static unsigned copies;
static VkExtent3D expected_extent;
uint64_t dm_android_nvn_clock_ns(void) { return 0; }
static void VKAPI_CALL record_copy(VkCommandBuffer command, VkBuffer buffer, VkImage image,
        VkImageLayout layout, uint32_t count, const VkBufferImageCopy *regions) {
    REQUIRE(command == S.command && buffer == (VkBuffer)(uintptr_t)4 && image == (VkImage)(uintptr_t)1);
    REQUIRE(layout == VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL && count == 1);
    REQUIRE(!regions->bufferOffset && !regions->bufferRowLength && !regions->bufferImageHeight);
    REQUIRE(regions->imageExtent.width == expected_extent.width && regions->imageExtent.height == expected_extent.height);
    REQUIRE(regions->imageExtent.depth == 1 && regions->imageSubresource.layerCount == 1);
    ++copies;
}

static void check_upload(unsigned format, unsigned w, unsigned h) {
    tex_t source = {.d = {.target = NVN_TEXTURE_TARGET_2D, .format = format,
                          .width = w, .height = h, .depth = 1, .levels = 1, .samples = 1}};
    nvn_tex_layout(&source.d, &source.L);
    uint32_t unpacked;
    int bpp;
    REQUIRE(nvn_bc_unpacked(format, &unpacked, &bpp));
    size_t pitch = ((w + 3) / 4) * source.L.bpb;
    size_t packed = pitch * ((h + 3) / 4), pixels = w * h * bpp;
    uint8_t *linear = malloc(packed), *swizzled = calloc(1, source.L.size), *decoded = malloc(pixels);
    REQUIRE(linear && swizzled && decoded);
    for (size_t i = 0; i < packed; ++i) linear[i] = (uint8_t)(i * 17u + i / 19);
    REQUIRE(!nvn_swizzle(&source.d, 0, 0, linear, pitch, swizzled));
    REQUIRE(!nvn_bc_decode(format, linear, pitch, w, h, decoded, w * bpp));
    expected_extent = (VkExtent3D){w,h,1};
    set_features(optimal);
    VkFormat native = texture_native_bc_format(&source);
    REQUIRE(native != VK_FORMAT_UNDEFINED);
    for (int decode = 0; decode <= 1; ++decode) for (int direct = 0; direct <= 1; ++direct) {
        VTexture t = {.image = (VkImage)(uintptr_t)1, .width = w, .height = h, .depth = 1,
            .format = decode ? texture_decoded_bc_format(unpacked) : native,
            .bpp = decode ? (unsigned)bpp : source.L.bpb};
        size_t bytes = decode ? pixels : packed;
        VBuffer transfer = {.b = (VkBuffer)(uintptr_t)4, .size = bytes, .map = malloc(bytes),
                            .usage = VK_BUFFER_USAGE_TRANSFER_SRC_BIT};
        REQUIRE(transfer.map);
        memset(transfer.map, 0x5a, bytes);
        G.retired_buffers[0] = &transfer;
        G.nretired = 1;
        direct_texture_staging = direct;
        uint64_t before = G.profile_temp_bytes[TEMP_TEXTURE_UPLOAD];
        copies = 0;
        REQUIRE(texture_stage_upload(&t, &source, swizzled, !texture_is_native_bc(&t)) == bytes);
        REQUIRE(G.profile_temp_bytes[TEMP_TEXTURE_UPLOAD] - before == ((direct && !decode) ? packed : 0));
        REQUIRE(!G.nretired && copies == 1 && S.ntemporary == 1 && S.temporaries[0] == &transfer);
        REQUIRE(!memcmp(transfer.map, decode ? decoded : linear, bytes));
        S.ntemporary = 0;
        free(transfer.map);
    }
    if (w == 1024) printf("NVN_BC_STAGE nvn=%#x extent=%ux%u blocks=%zu decoded=%zu\n", format, w, h, packed, pixels);
    free(decoded); free(swizzled); free(linear);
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
    FALLBACK(d.width, 0);
    FALLBACK(d.height, 0);
    FALLBACK(d.levels, 0);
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
    limits.maxExtent.depth = 0;
    REQUIRE(texture_native_bc_format(&texture) == VK_FORMAT_UNDEFINED);
    limits.maxExtent.depth = 1;
    limits.maxArrayLayers = 0;
    REQUIRE(texture_native_bc_format(&texture) == VK_FORMAT_UNDEFINED);
    limits.maxArrayLayers = 1;
    set_features(all | VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BIT);
    dm_vkCreateImage = create_image;
    dm_vkGetImageMemoryRequirements = requirements;
    dm_vkAllocateMemory = allocate_memory;
    dm_vkBindImageMemory = bind_image;
    dm_vkCreateImageView = create_view;
    dm_vkDestroyImage = destroy_image;
    dm_vkFreeMemory = free_memory;
    G.memory.memoryTypeCount = 2;
    G.memory.memoryTypes[0].propertyFlags = VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT;
    check_allocation(NONE, VK_SUCCESS, 0);
    check_allocation(CREATE, VK_ERROR_FORMAT_NOT_SUPPORTED, 1);
    check_allocation(SIZE, VK_SUCCESS, 1);
    check_allocation(TYPE, VK_SUCCESS, 1);
    check_allocation(BIND, VK_ERROR_FEATURE_NOT_PRESENT, 1);
    check_allocation(VIEW, VK_ERROR_INITIALIZATION_FAILED, 1);
    check_allocation(VIEW, VK_ERROR_FORMAT_NOT_SUPPORTED, 1);
    check_allocation(CREATE, VK_ERROR_OUT_OF_DEVICE_MEMORY, 0);
    check_allocation(BIND, VK_ERROR_DEVICE_LOST, 0);
    check_allocation(VIEW, VK_ERROR_OUT_OF_HOST_MEMORY, 0);
    /* The driver may also reject the decoded representation. Propagate
     * its error, with the first attempt fully retired and no third try. */
    attempts = 0;
    reject = VIEW;
    rejection = VK_ERROR_FORMAT_NOT_SUPPORTED;
    decoded_rejection = VK_ERROR_OUT_OF_DEVICE_MEMORY;
    VTexture t = {.format = VK_FORMAT_BC3_SRGB_BLOCK, .width = 17, .height = 9, .depth = 1,
                  .source = {.d = {.target = NVN_TEXTURE_TARGET_2D, .levels = 1}, .L = {.layers = 1}}};
    uint64_t before = G.native_bc_fallbacks;
    REQUIRE(texture_allocate_initial(&t, 71, 4) == VK_ERROR_OUT_OF_DEVICE_MEMORY);
    REQUIRE(attempts == 2 && !t.image && !t.view && !t.memory && !t.allocation_size);
    REQUIRE(G.native_bc_fallbacks == before && !live_images && !live_memory && !memory_stats.total_bytes);
    decoded_rejection = VK_ERROR_FORMAT_NOT_SUPPORTED;
    REQUIRE(texture_allocate_initial(&t, 71, 4) == VK_ERROR_FORMAT_NOT_SUPPORTED);
    REQUIRE(attempts == 3 && !texture_is_native_bc(&t) && G.native_bc_fallbacks == before);
    G.current_submission = &G.submission_slot;
    dm_vkCmdCopyBufferToImage = record_copy;
    limits = (VkImageFormatProperties){{4096,4096,1},12,1,VK_SAMPLE_COUNT_1_BIT,1u << 26};
    for (unsigned i = 0; i < 16; ++i) check_upload(0x41 + i, 17, 9);
    check_upload(0x41, 1024, 1024);
    check_upload(0x44, 1024, 1024);
    free(S.temporaries);
    printf("NVN_BC_HOST_OK formats=16 checks=%u\n", checks);
    return 0;
}
