/* First-party Rudroid source. See the repository LICENSE. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <unistd.h>
#include <vulkan/vk_icd.h>

#define EXPORT __attribute__((visibility("default")))

typedef struct {
    VkFormat bc;
    VkFormat carrier;
    uint32_t old_sampler_format;
    uint32_t new_sampler_format;
} Format;

/* The carrier determines block allocation and transfer. The last field
 * encodes the Bifrost sampler's compression index in bits 4 through 8. */
static const Format formats[] = {
    {VK_FORMAT_BC1_RGB_UNORM_BLOCK,  VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK,   0x010, 0x070},
    {VK_FORMAT_BC1_RGB_SRGB_BLOCK,   VK_FORMAT_ETC2_R8G8B8_SRGB_BLOCK,    0x010, 0x070},
    {VK_FORMAT_BC1_RGBA_UNORM_BLOCK, VK_FORMAT_ETC2_R8G8B8A1_UNORM_BLOCK, 0x130, 0x070},
    {VK_FORMAT_BC1_RGBA_SRGB_BLOCK,  VK_FORMAT_ETC2_R8G8B8A1_SRGB_BLOCK,  0x130, 0x070},
    {VK_FORMAT_BC2_UNORM_BLOCK,      VK_FORMAT_ETC2_R8G8B8A8_UNORM_BLOCK, 0x030, 0x080},
    {VK_FORMAT_BC2_SRGB_BLOCK,       VK_FORMAT_ETC2_R8G8B8A8_SRGB_BLOCK,  0x030, 0x080},
    {VK_FORMAT_BC3_UNORM_BLOCK,      VK_FORMAT_ETC2_R8G8B8A8_UNORM_BLOCK, 0x030, 0x090},
    {VK_FORMAT_BC3_SRGB_BLOCK,       VK_FORMAT_ETC2_R8G8B8A8_SRGB_BLOCK,  0x030, 0x090},
    {VK_FORMAT_BC4_UNORM_BLOCK,      VK_FORMAT_EAC_R11_UNORM_BLOCK,      0x020, 0x0a0},
    {VK_FORMAT_BC4_SNORM_BLOCK,      VK_FORMAT_EAC_R11_SNORM_BLOCK,      0x110, 0x0b0},
    {VK_FORMAT_BC5_UNORM_BLOCK,      VK_FORMAT_EAC_R11G11_UNORM_BLOCK,   0x040, 0x0c0},
    {VK_FORMAT_BC5_SNORM_BLOCK,      VK_FORMAT_EAC_R11G11_SNORM_BLOCK,   0x120, 0x0d0},
    {VK_FORMAT_BC6H_UFLOAT_BLOCK,    VK_FORMAT_ETC2_R8G8B8A8_UNORM_BLOCK, 0x030, 0x0e0},
    {VK_FORMAT_BC6H_SFLOAT_BLOCK,    VK_FORMAT_ETC2_R8G8B8A8_UNORM_BLOCK, 0x030, 0x0f0},
    {VK_FORMAT_BC7_UNORM_BLOCK,      VK_FORMAT_ETC2_R8G8B8A8_UNORM_BLOCK, 0x030, 0x100},
    {VK_FORMAT_BC7_SRGB_BLOCK,       VK_FORMAT_ETC2_R8G8B8A8_SRGB_BLOCK,  0x030, 0x100},
};
static const VkFormatFeatureFlags sample_and_copy =
    VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT | VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT |
    VK_FORMAT_FEATURE_TRANSFER_DST_BIT | VK_FORMAT_FEATURE_TRANSFER_SRC_BIT;
static const VkImageUsageFlags usable_images =
    VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT |
    VK_IMAGE_USAGE_TRANSFER_SRC_BIT;

/* Private ABI of the exact stock g24 build identified by the launcher. */
static const uintptr_t instance_proc_offset = 0x2fecc0;
static const uintptr_t create_view_offset = 0x311080;

static pthread_once_t init_once = PTHREAD_ONCE_INIT;
static void *vendor_library;
static uintptr_t vendor_base;
static PFN_vk_icdGetInstanceProcAddr vendor_gipa;
static PFN_vk_icdGetPhysicalDeviceProcAddr vendor_gpdpa;
static PFN_vk_icdNegotiateLoaderICDInterfaceVersion vendor_negotiate;
static uint32_t texture_features;

/* A truncated record after the feature word or a second feature word is
 * not reliable evidence. Drivers sharing a userspace build need not share
 * a decoder mask. With no evidence leave native entry points untouched. */
static uint32_t parse_texture_features(const uint8_t *properties, size_t end) {
    enum { kbase_texture_features_0 = 9 };
    bool found = false;
    uint32_t mask = 0;
    for (size_t offset = 0; offset < end;) {
        uint32_t tag;
        if (end - offset < sizeof(tag))
            return 0;
        memcpy(&tag, properties + offset, sizeof(tag));
        offset += sizeof(tag);
        size_t width = 1u << (tag & 3u);
        if (end - offset < width)
            return 0;
        if (tag >> 2 == kbase_texture_features_0) {
            if (found || width != sizeof(mask))
                return 0;
            memcpy(&mask, properties + offset, sizeof(mask));
            found = true;
        }
        offset += width;
    }
    return mask;
}

static uint32_t read_texture_features(void) {
    /* KBASE_IOCTL_GET_GPUPROPS returns packed little-endian tag/value
     * records. Match the /dev/mali0 node used by this exact ICD. The
     * same userspace build on another SoC can have fewer hardware decoders. */
    enum { kbase_ioctl_type = 0x80, kbase_get_gpuprops = 3 };
    struct {
        uint64_t buffer;
        uint32_t size;
        uint32_t flags;
    } request;
    uint8_t properties[4096];
    int mali = open("/dev/mali0", O_RDONLY | O_CLOEXEC);
    if (mali == -1)
        return 0;
    request.buffer = (uint64_t)(uintptr_t)properties;
    request.size = sizeof(properties);
    request.flags = 0;
    int written = ioctl(mali, _IOW(kbase_ioctl_type, kbase_get_gpuprops, __typeof__(request)), &request);
    close(mali);
    if (written < 0 || (size_t)written > sizeof(properties))
        return 0;

    return parse_texture_features(properties, (size_t)written);
}

static void open_vendor(void) {
    vendor_library = dlopen("/usr/lib/libmali.so.1.9.0", RTLD_LOCAL | RTLD_NOW);
    if (!vendor_library)
        return;
    vendor_gipa = (PFN_vk_icdGetInstanceProcAddr)dlsym(vendor_library, "vk_icdGetInstanceProcAddr");
    vendor_gpdpa = (PFN_vk_icdGetPhysicalDeviceProcAddr)dlsym(vendor_library, "vk_icdGetPhysicalDeviceProcAddr");
    vendor_negotiate = (PFN_vk_icdNegotiateLoaderICDInterfaceVersion)
        dlsym(vendor_library, "vk_icdNegotiateLoaderICDInterfaceVersion");

    /* The launcher checks the complete stock driver SHA-256. The address check
     * also rules out a different ICD at this entry point before any private ABI use. */
    const char *verified = getenv("RUDROID_MALI_G24_BC_VERIFIED");
    Dl_info info;
    if (verified && strcmp(verified, "1") == 0 && vendor_gipa &&
        dladdr((const void *)vendor_gipa, &info) &&
        (uintptr_t)vendor_gipa - (uintptr_t)info.dli_fbase == instance_proc_offset) {
        vendor_base = (uintptr_t)info.dli_fbase;
        texture_features = read_texture_features();
    }
}

__attribute__((destructor)) static void close_vendor(void) {
    if (vendor_library)
        dlclose(vendor_library);
}

static const Format *format_for(VkFormat bc) {
    for (size_t i = 0; i < sizeof(formats) / sizeof(formats[0]); ++i)
        if (formats[i].bc == bc) {
            uint32_t feature = 1u << (formats[i].new_sampler_format >> 4);
            return (texture_features & feature) ? &formats[i] : NULL;
        }
    return NULL;
}

static bool image_usage_supported(VkImageType type, VkImageTiling tiling,
                                  VkImageUsageFlags usage, VkImageCreateFlags flags) {
    return type == VK_IMAGE_TYPE_2D && tiling == VK_IMAGE_TILING_OPTIMAL &&
        flags == 0 && (usage & VK_IMAGE_USAGE_SAMPLED_BIT) && !(usage & ~usable_images);
}

static bool image_supported(const VkImageCreateInfo *info) {
    return !info->pNext && info->extent.depth == 1 &&
        info->arrayLayers == 1 && info->samples == VK_SAMPLE_COUNT_1_BIT &&
        image_usage_supported(info->imageType, info->tiling, info->usage, info->flags);
}

static void restrict_properties(VkImageFormatProperties *properties) {
    properties->maxArrayLayers = 1;
    properties->sampleCounts &= VK_SAMPLE_COUNT_1_BIT;
}

static _Atomic(PFN_vkGetPhysicalDeviceFormatProperties) next_vkGetPhysicalDeviceFormatProperties;
static _Atomic(PFN_vkGetPhysicalDeviceFormatProperties2) next_vkGetPhysicalDeviceFormatProperties2;
static _Atomic(PFN_vkGetPhysicalDeviceFormatProperties2KHR) next_vkGetPhysicalDeviceFormatProperties2KHR;
static _Atomic(PFN_vkGetPhysicalDeviceImageFormatProperties) next_vkGetPhysicalDeviceImageFormatProperties;
static _Atomic(PFN_vkGetPhysicalDeviceImageFormatProperties2) next_vkGetPhysicalDeviceImageFormatProperties2;
static _Atomic(PFN_vkGetPhysicalDeviceImageFormatProperties2KHR) next_vkGetPhysicalDeviceImageFormatProperties2KHR;
static _Atomic(PFN_vkGetDeviceProcAddr) next_vkGetDeviceProcAddr;
static _Atomic(PFN_vkCreateImage) next_vkCreateImage;
static _Atomic(PFN_vkCreateImageView) next_vkCreateImageView;
static _Atomic(PFN_vkGetDeviceImageMemoryRequirements) next_vkGetDeviceImageMemoryRequirements;
static _Atomic(PFN_vkGetDeviceImageMemoryRequirementsKHR) next_vkGetDeviceImageMemoryRequirementsKHR;

#define NEXT(name) atomic_load_explicit(&next_##name, memory_order_relaxed)

static VKAPI_ATTR void VKAPI_CALL patch_vkGetPhysicalDeviceFormatProperties(
    VkPhysicalDevice physical, VkFormat vk_format, VkFormatProperties *properties) {
    const Format *format = format_for(vk_format);
    if (!format) {
        NEXT(vkGetPhysicalDeviceFormatProperties)(physical, vk_format, properties);
        return;
    }
    VkFormatProperties carrier;
    NEXT(vkGetPhysicalDeviceFormatProperties)(physical, format->carrier, &carrier);
    *properties = (VkFormatProperties){.optimalTilingFeatures = carrier.optimalTilingFeatures & sample_and_copy};
}

static void format_properties2(PFN_vkGetPhysicalDeviceFormatProperties2 query, VkPhysicalDevice physical,
                               VkFormat vk_format, VkFormatProperties2 *properties) {
    query(physical, vk_format, properties);
    const Format *format = format_for(vk_format);
    if (!format)
        return;
    VkFormatProperties2 carrier = {.sType = VK_STRUCTURE_TYPE_FORMAT_PROPERTIES_2};
    query(physical, format->carrier, &carrier);
    VkFormatFeatureFlags flags = carrier.formatProperties.optimalTilingFeatures & sample_and_copy;
    properties->formatProperties = (VkFormatProperties){.optimalTilingFeatures = flags};
    for (VkBaseOutStructure *out = properties->pNext; out; out = out->pNext) {
        if (out->sType == VK_STRUCTURE_TYPE_FORMAT_PROPERTIES_3) {
            VkFormatProperties3 *extended = (VkFormatProperties3 *)out;
            extended->linearTilingFeatures = 0;
            extended->optimalTilingFeatures = flags;
            extended->bufferFeatures = 0;
        }
    }
}

static VKAPI_ATTR void VKAPI_CALL patch_vkGetPhysicalDeviceFormatProperties2(
    VkPhysicalDevice physical, VkFormat format, VkFormatProperties2 *properties) {
    format_properties2(NEXT(vkGetPhysicalDeviceFormatProperties2), physical, format, properties);
}

static VKAPI_ATTR void VKAPI_CALL patch_vkGetPhysicalDeviceFormatProperties2KHR(
    VkPhysicalDevice physical, VkFormat format, VkFormatProperties2 *properties) {
    format_properties2(NEXT(vkGetPhysicalDeviceFormatProperties2KHR), physical, format, properties);
}

static VKAPI_ATTR VkResult VKAPI_CALL patch_vkGetPhysicalDeviceImageFormatProperties(
    VkPhysicalDevice physical, VkFormat vk_format, VkImageType type, VkImageTiling tiling,
    VkImageUsageFlags usage, VkImageCreateFlags flags, VkImageFormatProperties *properties) {
    const Format *format = format_for(vk_format);
    if (!format)
        return NEXT(vkGetPhysicalDeviceImageFormatProperties)(physical, vk_format, type, tiling, usage, flags, properties);
    if (!image_usage_supported(type, tiling, usage, flags)) {
        *properties = (VkImageFormatProperties){0};
        return VK_ERROR_FORMAT_NOT_SUPPORTED;
    }
    VkResult result = NEXT(vkGetPhysicalDeviceImageFormatProperties)(physical, format->carrier, type, tiling,
                                                                   usage, flags, properties);
    if (result == VK_SUCCESS)
        restrict_properties(properties);
    return result;
}

static VkResult image_format_properties2(PFN_vkGetPhysicalDeviceImageFormatProperties2 query, VkPhysicalDevice physical,
                                        const VkPhysicalDeviceImageFormatInfo2 *info, VkImageFormatProperties2 *properties) {
    const Format *format = format_for(info->format);
    if (!format)
        return query(physical, info, properties);
    if (info->pNext || properties->pNext || !image_usage_supported(info->type, info->tiling, info->usage, info->flags)) {
        properties->imageFormatProperties = (VkImageFormatProperties){0};
        return VK_ERROR_FORMAT_NOT_SUPPORTED;
    }
    VkPhysicalDeviceImageFormatInfo2 carrier = *info;
    carrier.format = format->carrier;
    VkResult result = query(physical, &carrier, properties);
    if (result == VK_SUCCESS)
        restrict_properties(&properties->imageFormatProperties);
    return result;
}

static VKAPI_ATTR VkResult VKAPI_CALL patch_vkGetPhysicalDeviceImageFormatProperties2(
    VkPhysicalDevice physical, const VkPhysicalDeviceImageFormatInfo2 *info, VkImageFormatProperties2 *properties) {
    return image_format_properties2(NEXT(vkGetPhysicalDeviceImageFormatProperties2), physical, info, properties);
}

static VKAPI_ATTR VkResult VKAPI_CALL patch_vkGetPhysicalDeviceImageFormatProperties2KHR(
    VkPhysicalDevice physical, const VkPhysicalDeviceImageFormatInfo2 *info, VkImageFormatProperties2 *properties) {
    return image_format_properties2(NEXT(vkGetPhysicalDeviceImageFormatProperties2KHR), physical, info, properties);
}

static VKAPI_ATTR VkResult VKAPI_CALL patch_vkCreateImage(
    VkDevice device, const VkImageCreateInfo *info, const VkAllocationCallbacks *allocator, VkImage *image) {
    const Format *format = format_for(info->format);
    if (!format)
        return NEXT(vkCreateImage)(device, info, allocator, image);
    if (!image_supported(info))
        return VK_ERROR_FORMAT_NOT_SUPPORTED;
    VkImageCreateInfo carrier = *info;
    carrier.format = format->carrier;
    return NEXT(vkCreateImage)(device, &carrier, allocator, image);
}

static bool patch_sampler(VkImageView view, const Format *format) {
    const size_t sampler_word = 0x9c;
    const uint32_t format_mask = 0x1ffu << 18;
    unsigned char *object = (unsigned char *)(uintptr_t)view;
    uint32_t word;
    memcpy(&word, object + sampler_word, sizeof(word));
    if ((word & format_mask) != (format->old_sampler_format << 18))
        return false;
    word = (word & ~format_mask) | (format->new_sampler_format << 18);
    memcpy(object + sampler_word, &word, sizeof(word));
    return true;
}

static VKAPI_ATTR VkResult VKAPI_CALL patch_vkCreateImageView(
    VkDevice device, const VkImageViewCreateInfo *info, const VkAllocationCallbacks *allocator, VkImageView *view) {
    const Format *format = format_for(info->format);
    PFN_vkCreateImageView create = NEXT(vkCreateImageView);
    if (!format)
        return create(device, info, allocator, view);
    /* Immutable alias images have the same 4x4 block geometry and block size
     * as the carrier. Only the new view's sampler format needs to change.
     * The vendor format table is shared by native ETC2 users and stays intact. */
    if ((uintptr_t)create != vendor_base + create_view_offset || info->pNext ||
        info->flags || info->viewType != VK_IMAGE_VIEW_TYPE_2D ||
        info->subresourceRange.aspectMask != VK_IMAGE_ASPECT_COLOR_BIT ||
        info->subresourceRange.baseArrayLayer ||
        (info->subresourceRange.layerCount != 1 && info->subresourceRange.layerCount != VK_REMAINING_ARRAY_LAYERS))
        return VK_ERROR_FORMAT_NOT_SUPPORTED;

    PFN_vkGetDeviceProcAddr gdpa = NEXT(vkGetDeviceProcAddr);
    PFN_vkDestroyImageView destroy = gdpa ? (PFN_vkDestroyImageView)gdpa(device, "vkDestroyImageView") : NULL;
    if (!destroy)
        return VK_ERROR_INITIALIZATION_FAILED;

    VkImageViewCreateInfo carrier = *info;
    carrier.format = format->carrier;
    /* BC6H supplies RGB; Vulkan exposes an implicit alpha of one. Let
     * explicit requests for source alpha see that constant in any channel. */
    if (info->format == VK_FORMAT_BC6H_UFLOAT_BLOCK || info->format == VK_FORMAT_BC6H_SFLOAT_BLOCK) {
        VkComponentMapping *mapping = &carrier.components;
        if (mapping->r == VK_COMPONENT_SWIZZLE_A) mapping->r = VK_COMPONENT_SWIZZLE_ONE;
        if (mapping->g == VK_COMPONENT_SWIZZLE_A) mapping->g = VK_COMPONENT_SWIZZLE_ONE;
        if (mapping->b == VK_COMPONENT_SWIZZLE_A) mapping->b = VK_COMPONENT_SWIZZLE_ONE;
        if (mapping->a == VK_COMPONENT_SWIZZLE_IDENTITY || mapping->a == VK_COMPONENT_SWIZZLE_A)
            mapping->a = VK_COMPONENT_SWIZZLE_ONE;
    }
    VkImageView new_view;
    VkResult result = create(device, &carrier, allocator, &new_view);
    if (result != VK_SUCCESS)
        return result;
    if (!patch_sampler(new_view, format)) {
        destroy(device, new_view, allocator);
        return VK_ERROR_FORMAT_NOT_SUPPORTED;
    }
    *view = new_view;
    return VK_SUCCESS;
}

static void device_image_requirements(PFN_vkGetDeviceImageMemoryRequirements query, VkDevice device,
                                      const VkDeviceImageMemoryRequirements *info, VkMemoryRequirements2 *memory) {
    const Format *format = format_for(info->pCreateInfo->format);
    if (!format || !image_supported(info->pCreateInfo)) {
        query(device, info, memory);
        return;
    }
    VkImageCreateInfo carrier = *info->pCreateInfo;
    carrier.format = format->carrier;
    VkDeviceImageMemoryRequirements translated = *info;
    translated.pCreateInfo = &carrier;
    query(device, &translated, memory);
}

static VKAPI_ATTR void VKAPI_CALL patch_vkGetDeviceImageMemoryRequirements(
    VkDevice device, const VkDeviceImageMemoryRequirements *info, VkMemoryRequirements2 *memory) {
    device_image_requirements(NEXT(vkGetDeviceImageMemoryRequirements), device, info, memory);
}

static VKAPI_ATTR void VKAPI_CALL patch_vkGetDeviceImageMemoryRequirementsKHR(
    VkDevice device, const VkDeviceImageMemoryRequirements *info, VkMemoryRequirements2 *memory) {
    device_image_requirements(NEXT(vkGetDeviceImageMemoryRequirementsKHR), device, info, memory);
}

static VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL patch_vkGetDeviceProcAddr(VkDevice device, const char *name);

#define REPLACE(entry) do { \
    if (strcmp(name, #entry) == 0) { \
        atomic_store_explicit(&next_##entry, (PFN_##entry)original, memory_order_relaxed); \
        return (PFN_vkVoidFunction)patch_##entry; \
    } \
} while (0)

static PFN_vkVoidFunction route(const char *name, PFN_vkVoidFunction original) {
    if (!original || !texture_features)
        return original;
    REPLACE(vkGetDeviceProcAddr);
    REPLACE(vkGetPhysicalDeviceFormatProperties);
    REPLACE(vkGetPhysicalDeviceFormatProperties2);
    REPLACE(vkGetPhysicalDeviceFormatProperties2KHR);
    REPLACE(vkGetPhysicalDeviceImageFormatProperties);
    REPLACE(vkGetPhysicalDeviceImageFormatProperties2);
    REPLACE(vkGetPhysicalDeviceImageFormatProperties2KHR);
    REPLACE(vkCreateImage);
    REPLACE(vkCreateImageView);
    REPLACE(vkGetDeviceImageMemoryRequirements);
    REPLACE(vkGetDeviceImageMemoryRequirementsKHR);
    return original;
}

static VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL patch_vkGetDeviceProcAddr(VkDevice device, const char *name) {
    return route(name, NEXT(vkGetDeviceProcAddr)(device, name));
}

EXPORT VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vk_icdGetInstanceProcAddr(VkInstance instance, const char *name) {
    pthread_once(&init_once, open_vendor);
    if (!vendor_gipa)
        return NULL;
    if (strcmp(name, "vk_icdGetInstanceProcAddr") == 0)
        return (PFN_vkVoidFunction)vk_icdGetInstanceProcAddr;
    if (strcmp(name, "vk_icdGetPhysicalDeviceProcAddr") == 0 && vendor_gpdpa)
        return (PFN_vkVoidFunction)vk_icdGetPhysicalDeviceProcAddr;
    if (strcmp(name, "vk_icdNegotiateLoaderICDInterfaceVersion") == 0 && vendor_negotiate)
        return (PFN_vkVoidFunction)vk_icdNegotiateLoaderICDInterfaceVersion;
    return route(name, vendor_gipa(instance, name));
}

EXPORT VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vk_icdGetPhysicalDeviceProcAddr(VkInstance instance, const char *name) {
    pthread_once(&init_once, open_vendor);
    return vendor_gpdpa ? route(name, vendor_gpdpa(instance, name)) : NULL;
}

EXPORT VKAPI_ATTR VkResult VKAPI_CALL vk_icdNegotiateLoaderICDInterfaceVersion(uint32_t *version) {
    pthread_once(&init_once, open_vendor);
    return vendor_negotiate ? vendor_negotiate(version) : VK_ERROR_INCOMPATIBLE_DRIVER;
}
