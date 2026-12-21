/* INPUT: Synthetic KBASE properties and Vulkan calls. No device is opened.
 * OUTPUT: Verified BC query, transfer, view and fallback contracts.
 * POS: Linux host test of the real ICD routing code with a stand-in vendor. */
#include "../mali_g24_icd.c"
#include "../../../bc_sampling.h"
#include <stdio.h>

static unsigned checks;
#define CHECK(test) do { ++checks; if (!(test)) { \
    fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #test); exit(1); \
} } while (0)

static VkFormat last_format;
static VkComponentMapping swizzle;
static VkResult response;
static uint8_t object[0xa0];
static uint32_t vendor_word;
static unsigned created, destroyed;
static const uint32_t guard = 0xa0034195u;

static void check_masks(void) {
    /* Packed 8-, 32-, and 16-bit records. The middle tag is feature word 0. */
    const uint8_t data[] = {4,0,0,0,99, 38,0,0,0,0x80,0x04,0x01,0, 41,0,0,0,1,2};
    for (size_t n = 0; n <= sizeof(data); ++n)
        CHECK(parse_texture_features(data, n) == ((n == 13 || n == sizeof(data)) ? 0x10480u : 0));
    uint8_t twice[sizeof(data) * 2];
    memcpy(twice, data, sizeof(data));
    memcpy(twice + sizeof(data), data, sizeof(data));
    CHECK(parse_texture_features(twice, sizeof(twice)) == 0);
    twice[5] = 37; /* A 16-bit feature word is not the expected ABI. */
    CHECK(parse_texture_features(twice, 11) == 0);
    texture_features = parse_texture_features(data, sizeof(data));
    CHECK(format_for(VK_FORMAT_BC1_RGB_UNORM_BLOCK));
    CHECK(format_for(VK_FORMAT_BC4_UNORM_BLOCK));
    CHECK(format_for(VK_FORMAT_BC7_SRGB_BLOCK));
    CHECK(!format_for(VK_FORMAT_BC4_SNORM_BLOCK));
    CHECK(!format_for(VK_FORMAT_BC5_UNORM_BLOCK));
    CHECK(!format_for(VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK));
    CHECK(!format_for(VK_FORMAT_ASTC_4x4_UNORM_BLOCK));
}

static void VKAPI_CALL properties(VkPhysicalDevice device, VkFormat format, VkFormatProperties *out) {
    (void)device;
    last_format = format;
    *out = (VkFormatProperties){1, sample_and_copy | VK_FORMAT_FEATURE_BLIT_SRC_BIT, 2};
}
static void VKAPI_CALL properties2(VkPhysicalDevice device, VkFormat format, VkFormatProperties2 *out) {
    properties(device, format, &out->formatProperties);
}
static VkResult VKAPI_CALL limits(VkPhysicalDevice device, VkFormat format, VkImageType type,
        VkImageTiling tiling, VkImageUsageFlags usage, VkImageCreateFlags flags, VkImageFormatProperties *out) {
    (void)device; (void)type; (void)tiling; (void)usage; (void)flags;
    last_format = format;
    *out = (VkImageFormatProperties){{2048, 1024, 1}, 10, 24, 5, 4000000};
    return response;
}
static VkResult VKAPI_CALL limits2(VkPhysicalDevice device, const VkPhysicalDeviceImageFormatInfo2 *info,
        VkImageFormatProperties2 *out) {
    return limits(device, info->format, info->type, info->tiling, info->usage, info->flags, &out->imageFormatProperties);
}
static VkResult VKAPI_CALL image(VkDevice device, const VkImageCreateInfo *info,
        const VkAllocationCallbacks *allocator, VkImage *out) {
    (void)device; (void)allocator; (void)out;
    last_format = info->format;
    CHECK(info->extent.width == 17 && info->extent.height == 9 && info->mipLevels == 5);
    return response;
}
static void VKAPI_CALL requirements(VkDevice device, const VkDeviceImageMemoryRequirements *info,
        VkMemoryRequirements2 *memory) {
    (void)device;
    last_format = info->pCreateInfo->format;
    memory->memoryRequirements.size = 1024;
}
static VkResult VKAPI_CALL view(VkDevice device, const VkImageViewCreateInfo *info,
        const VkAllocationCallbacks *allocator, VkImageView *out) {
    (void)device; (void)allocator;
    last_format = info->format;
    swizzle = info->components;
    CHECK(info->subresourceRange.baseMipLevel == 3);
    if (response != VK_SUCCESS) return response;
    ++created;
    memcpy(object + 0x9c, &vendor_word, 4);
    *out = (VkImageView)(uintptr_t)object;
    return VK_SUCCESS;
}
static void VKAPI_CALL destroy(VkDevice device, VkImageView handle, const VkAllocationCallbacks *allocator) {
    (void)device; (void)allocator;
    CHECK(handle == (VkImageView)(uintptr_t)object);
    ++destroyed;
}
static PFN_vkVoidFunction VKAPI_CALL get_proc(VkDevice device, const char *name) {
    (void)device;
    return !strcmp(name, "vkDestroyImageView") ? (PFN_vkVoidFunction)destroy : NULL;
}

static VkImageCreateInfo sample_image(VkFormat format) {
    return (VkImageCreateInfo){
        .sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO, .format = format,
        .imageType = VK_IMAGE_TYPE_2D, .extent = {17, 9, 1}, .mipLevels = 5, .arrayLayers = 1,
        .samples = VK_SAMPLE_COUNT_1_BIT, .tiling = VK_IMAGE_TILING_OPTIMAL, .usage = usable_images,
    };
}

static VkImageViewCreateInfo sample_view(VkFormat format) {
    return (VkImageViewCreateInfo){
        .sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO, .format = format,
        .viewType = VK_IMAGE_VIEW_TYPE_2D, .subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 3, 1, 0, 1},
    };
}

static void bind_vendor(void) {
    texture_features = 0;
    PFN_vkVoidFunction original = (PFN_vkVoidFunction)image;
    CHECK(route("vkCreateImage", original) == original);
    texture_features = UINT32_MAX;
    CHECK(route("vkCreateImage", NULL) == NULL);
    CHECK(route("vkCmdBlitImage", original) == original);
    CHECK(route("vkGetPhysicalDeviceFeatures", original) == original);
#define BIND(entry, vendor) CHECK(route(#entry, (PFN_vkVoidFunction)vendor) == (PFN_vkVoidFunction)patch_##entry)
    BIND(vkGetPhysicalDeviceFormatProperties, properties);
    BIND(vkGetPhysicalDeviceFormatProperties2, properties2);
    BIND(vkGetPhysicalDeviceFormatProperties2KHR, properties2);
    BIND(vkGetPhysicalDeviceImageFormatProperties, limits);
    BIND(vkGetPhysicalDeviceImageFormatProperties2, limits2);
    BIND(vkGetPhysicalDeviceImageFormatProperties2KHR, limits2);
    BIND(vkGetDeviceProcAddr, get_proc);
    BIND(vkCreateImage, image);
    BIND(vkCreateImageView, view);
    BIND(vkGetDeviceImageMemoryRequirements, requirements);
    BIND(vkGetDeviceImageMemoryRequirementsKHR, requirements);
#undef BIND
    vendor_base = (uintptr_t)view - create_view_offset;
}

static void check_format(VkFormat bc, VkFormat carrier, unsigned decoder, unsigned old) {
    /* Simulate a device supporting only this decoder, then one missing it. */
    texture_features = 1u << decoder;
    const Format *f = format_for(bc);
    CHECK(f && f->carrier == carrier);
    VkFormatProperties p;
    patch_vkGetPhysicalDeviceFormatProperties(NULL, bc, &p);
    CHECK(last_format == carrier && p.optimalTilingFeatures == sample_and_copy);
    CHECK(rd_bc_sampled_2d(NULL, patch_vkGetPhysicalDeviceImageFormatProperties, bc,
                           p.optimalTilingFeatures, 17, 9, 5));
    CHECK(!rd_bc_sampled_2d(NULL, patch_vkGetPhysicalDeviceImageFormatProperties, bc,
                            p.optimalTilingFeatures, 2049, 9, 5));
    CHECK(!p.linearTilingFeatures && !p.bufferFeatures);
    VkFormatProperties3 p3 = {.sType = VK_STRUCTURE_TYPE_FORMAT_PROPERTIES_3};
    VkFormatProperties2 p2 = {.sType = VK_STRUCTURE_TYPE_FORMAT_PROPERTIES_2, .pNext = &p3};
    for (int khr = 0; khr < 2; ++khr) {
        p3.linearTilingFeatures = p3.bufferFeatures = p3.optimalTilingFeatures = UINT64_MAX;
        (khr ? patch_vkGetPhysicalDeviceFormatProperties2KHR : patch_vkGetPhysicalDeviceFormatProperties2)(NULL, bc, &p2);
        CHECK(p2.formatProperties.optimalTilingFeatures == sample_and_copy && last_format == carrier);
        CHECK(!p3.linearTilingFeatures && !p3.bufferFeatures && p3.optimalTilingFeatures == sample_and_copy);
    }
    VkImageCreateInfo ci = sample_image(bc);
    VkImage handle = VK_NULL_HANDLE;
    CHECK(patch_vkCreateImage(NULL, &ci, NULL, &handle) == VK_SUCCESS);
    CHECK(last_format == carrier && ci.format == bc);
    VkDeviceImageMemoryRequirements req = {.sType = VK_STRUCTURE_TYPE_DEVICE_IMAGE_MEMORY_REQUIREMENTS, .pCreateInfo = &ci};
    VkMemoryRequirements2 mem = {.sType = VK_STRUCTURE_TYPE_MEMORY_REQUIREMENTS_2};
    VkPhysicalDeviceImageFormatInfo2 query = {.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_IMAGE_FORMAT_INFO_2,
        .type = ci.imageType, .tiling = ci.tiling, .usage = ci.usage, .format = bc};
    VkImageFormatProperties2 result = {.sType = VK_STRUCTURE_TYPE_IMAGE_FORMAT_PROPERTIES_2};
    for (int khr = 0; khr < 2; ++khr) {
        mem.memoryRequirements.size = 0;
        (khr ? patch_vkGetDeviceImageMemoryRequirementsKHR : patch_vkGetDeviceImageMemoryRequirements)(NULL, &req, &mem);
        CHECK(last_format == carrier && mem.memoryRequirements.size == 1024 && ci.format == bc);
        CHECK((khr ? patch_vkGetPhysicalDeviceImageFormatProperties2KHR :
               patch_vkGetPhysicalDeviceImageFormatProperties2)(NULL, &query, &result) == VK_SUCCESS);
        CHECK(last_format == carrier && query.format == bc && result.imageFormatProperties.maxMipLevels == 10);
        CHECK(result.imageFormatProperties.maxArrayLayers == 1 && result.imageFormatProperties.sampleCounts == 1);
    }
    VkImageViewCreateInfo vi = sample_view(bc);
    VkImageView v = VK_NULL_HANDLE;
    vendor_word = guard | (old << 18);
    CHECK(patch_vkCreateImageView(NULL, &vi, NULL, &v) == VK_SUCCESS);
    uint32_t patched;
    memcpy(&patched, object + 0x9c, 4);
    CHECK(last_format == carrier && vi.format == bc && patched == (guard | (decoder << 22)));
    bool rgb16 = bc == VK_FORMAT_BC6H_SFLOAT_BLOCK || bc == VK_FORMAT_BC6H_UFLOAT_BLOCK;
    CHECK(swizzle.a == (rgb16 ? VK_COMPONENT_SWIZZLE_ONE : VK_COMPONENT_SWIZZLE_IDENTITY));
    destroy(NULL, v, NULL);
    if (rgb16) {
        vi.components = (VkComponentMapping){VK_COMPONENT_SWIZZLE_A, VK_COMPONENT_SWIZZLE_A,
                                             VK_COMPONENT_SWIZZLE_A, VK_COMPONENT_SWIZZLE_R};
        vi.subresourceRange.layerCount = VK_REMAINING_ARRAY_LAYERS;
        CHECK(patch_vkCreateImageView(NULL, &vi, NULL, &v) == VK_SUCCESS);
        CHECK(swizzle.r == VK_COMPONENT_SWIZZLE_ONE && swizzle.g == VK_COMPONENT_SWIZZLE_ONE &&
              swizzle.b == VK_COMPONENT_SWIZZLE_ONE && swizzle.a == VK_COMPONENT_SWIZZLE_R);
        destroy(NULL, v, NULL);
    }
    texture_features = ~(1u << decoder);
    CHECK(!format_for(bc));
    patch_vkGetPhysicalDeviceFormatProperties(NULL, bc, &p);
    CHECK(last_format == bc && (p.optimalTilingFeatures & VK_FORMAT_FEATURE_BLIT_SRC_BIT));
    CHECK(patch_vkCreateImage(NULL, &ci, NULL, &handle) == VK_SUCCESS && last_format == bc);
}

static void check_exclusions(void) {
    const VkFormat bc = VK_FORMAT_BC3_UNORM_BLOCK;
    texture_features = UINT32_MAX;
    VkImageCreateInfo ci = sample_image(bc);
    VkImage handle = VK_NULL_HANDLE;
#define REFUSE(field, value) do { \
    VkImageCreateInfo bad = ci; bad.field = (value); last_format = VK_FORMAT_UNDEFINED; \
    CHECK(patch_vkCreateImage(NULL, &bad, NULL, &handle) == VK_ERROR_FORMAT_NOT_SUPPORTED); \
    CHECK(last_format == VK_FORMAT_UNDEFINED); \
} while (0)
    REFUSE(imageType, VK_IMAGE_TYPE_3D);
    REFUSE(tiling, VK_IMAGE_TILING_LINEAR);
    REFUSE(usage, VK_IMAGE_USAGE_TRANSFER_SRC_BIT);
    REFUSE(usage, ci.usage | VK_IMAGE_USAGE_STORAGE_BIT);
    REFUSE(usage, ci.usage | VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT);
    REFUSE(flags, VK_IMAGE_CREATE_CUBE_COMPATIBLE_BIT);
    REFUSE(flags, VK_IMAGE_CREATE_MUTABLE_FORMAT_BIT);
    REFUSE(flags, VK_IMAGE_CREATE_ALIAS_BIT);
    REFUSE(extent.depth, 2);
    REFUSE(samples, VK_SAMPLE_COUNT_4_BIT);
    REFUSE(arrayLayers, 2);
    REFUSE(pNext, &ci);
#undef REFUSE
    VkImageFormatProperties limit;
    CHECK(patch_vkGetPhysicalDeviceImageFormatProperties(NULL, bc, ci.imageType, ci.tiling,
            ci.usage, 0, &limit) == VK_SUCCESS);
    CHECK(limit.maxArrayLayers == 1 && limit.sampleCounts == 1 && limit.maxExtent.width == 2048);
    CHECK(patch_vkGetPhysicalDeviceImageFormatProperties(NULL, bc, ci.imageType, ci.tiling,
            ci.usage, VK_IMAGE_CREATE_MUTABLE_FORMAT_BIT, &limit) == VK_ERROR_FORMAT_NOT_SUPPORTED);
    CHECK(!limit.maxExtent.width && !limit.maxArrayLayers && !limit.sampleCounts);
    VkPhysicalDeviceImageFormatInfo2 query = {.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_IMAGE_FORMAT_INFO_2,
        .type = ci.imageType, .tiling = ci.tiling, .usage = ci.usage, .format = bc, .pNext = &ci};
    VkImageFormatProperties2 result = {.sType = VK_STRUCTURE_TYPE_IMAGE_FORMAT_PROPERTIES_2};
    CHECK(patch_vkGetPhysicalDeviceImageFormatProperties2(NULL, &query, &result) == VK_ERROR_FORMAT_NOT_SUPPORTED);
    query.pNext = NULL;
    result.pNext = &ci;
    CHECK(patch_vkGetPhysicalDeviceImageFormatProperties2KHR(NULL, &query, &result) == VK_ERROR_FORMAT_NOT_SUPPORTED);

    VkImageViewCreateInfo vi = sample_view(bc);
    VkImageView v = VK_NULL_HANDLE;
    unsigned calls = created;
#define REFUSE_VIEW(field, value) do { \
    VkImageViewCreateInfo bad = vi; bad.field = (value); \
    CHECK(patch_vkCreateImageView(NULL, &bad, NULL, &v) == VK_ERROR_FORMAT_NOT_SUPPORTED); \
} while (0)
    REFUSE_VIEW(viewType, VK_IMAGE_VIEW_TYPE_2D_ARRAY);
    REFUSE_VIEW(flags, 1);
    REFUSE_VIEW(pNext, &vi);
    REFUSE_VIEW(subresourceRange.aspectMask, VK_IMAGE_ASPECT_DEPTH_BIT);
    REFUSE_VIEW(subresourceRange.baseArrayLayer, 1);
    REFUSE_VIEW(subresourceRange.layerCount, 2);
#undef REFUSE_VIEW
    ++vendor_base;
    CHECK(patch_vkCreateImageView(NULL, &vi, NULL, &v) == VK_ERROR_FORMAT_NOT_SUPPORTED);
    --vendor_base;
    CHECK(created == calls && v == VK_NULL_HANDLE);
    response = VK_ERROR_OUT_OF_DEVICE_MEMORY;
    CHECK(patch_vkCreateImage(NULL, &ci, NULL, &handle) == response);
    CHECK(patch_vkCreateImageView(NULL, &vi, NULL, &v) == response);
    CHECK(created == calls && destroyed == calls && v == VK_NULL_HANDLE);
    response = VK_SUCCESS;
    vendor_word = guard; /* wrong sampler: tear down before publishing */
    CHECK(patch_vkCreateImageView(NULL, &vi, NULL, &v) == VK_ERROR_FORMAT_NOT_SUPPORTED);
    CHECK(created == calls + 1 && destroyed == created && v == VK_NULL_HANDLE);
    vi.format = VK_FORMAT_ETC2_R8G8B8A8_UNORM_BLOCK;
    CHECK(patch_vkCreateImageView(NULL, &vi, NULL, &v) == VK_SUCCESS && last_format == vi.format);
    destroy(NULL, v, NULL);
    ci.format = VK_FORMAT_ASTC_8x8_SRGB_BLOCK;
    ci.arrayLayers = 3;
    CHECK(patch_vkCreateImage(NULL, &ci, NULL, &handle) == VK_SUCCESS && last_format == ci.format);
}

int main(void) {
    check_masks();
    bind_vendor();
    /* Independent oracle in Vulkan enum order, including both 8-byte
     * families and every sRGB/SNORM/float distinction. */
    const VkFormat carrier[] = {
        VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK, VK_FORMAT_ETC2_R8G8B8_SRGB_BLOCK,
        VK_FORMAT_ETC2_R8G8B8A1_UNORM_BLOCK, VK_FORMAT_ETC2_R8G8B8A1_SRGB_BLOCK,
        VK_FORMAT_ETC2_R8G8B8A8_UNORM_BLOCK, VK_FORMAT_ETC2_R8G8B8A8_SRGB_BLOCK,
        VK_FORMAT_ETC2_R8G8B8A8_UNORM_BLOCK, VK_FORMAT_ETC2_R8G8B8A8_SRGB_BLOCK,
        VK_FORMAT_EAC_R11_UNORM_BLOCK, VK_FORMAT_EAC_R11_SNORM_BLOCK,
        VK_FORMAT_EAC_R11G11_UNORM_BLOCK, VK_FORMAT_EAC_R11G11_SNORM_BLOCK,
        VK_FORMAT_ETC2_R8G8B8A8_UNORM_BLOCK, VK_FORMAT_ETC2_R8G8B8A8_UNORM_BLOCK,
        VK_FORMAT_ETC2_R8G8B8A8_UNORM_BLOCK, VK_FORMAT_ETC2_R8G8B8A8_SRGB_BLOCK,
    };
    const unsigned index[] = {7,7,7,7,8,8,9,9,10,11,12,13,14,15,16,16};
    const unsigned previous[] = {1,1,19,19,3,3,3,3,2,17,4,18,3,3,3,3};
    for (unsigned i = 0; i < 16; ++i)
        check_format(VK_FORMAT_BC1_RGB_UNORM_BLOCK + i, carrier[i], index[i], previous[i] << 4);
    check_exclusions();
    CHECK(created == destroyed);
    printf("BC_ICD_HOST_OK formats=16 checks=%u views=%u\n", checks, created);
    return 0;
}
