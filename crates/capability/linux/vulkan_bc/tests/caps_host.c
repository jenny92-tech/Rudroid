/* First-party Rudroid source. See the repository LICENSE. */
// INPUT: Synthetic native, partial and unsupported Vulkan devices.
// OUTPUT: Per-device inventory and exact bounds for the shared admission check.
// POS: Host regression for clients without an ICD, desktop, or GPU.
#define main caps_main
#include "../bc_caps.c"
#undef main

static unsigned checks, reports, fills, destroys;
static uint32_t device_count = 3;
static VkResult fill_result;
static VkDeviceSize max_bytes = 1u << 25;
#define CHECK(test) do { ++checks; if (!(test)) { \
    fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #test); exit(1); \
} } while (0)
#define DEVICE(n) ((VkPhysicalDevice)(uintptr_t)(n))
#define INSTANCE ((VkInstance)(uintptr_t)5)
static const VkFormatFeatureFlags all = VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT |
    VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT | VK_FORMAT_FEATURE_TRANSFER_DST_BIT |
    VK_FORMAT_FEATURE_TRANSFER_SRC_BIT;

VKAPI_ATTR VkResult VKAPI_CALL vkCreateInstance(const VkInstanceCreateInfo *info,
        const VkAllocationCallbacks *allocator, VkInstance *instance) {
    CHECK(!allocator && !info->pNext && !info->enabledExtensionCount && !info->enabledLayerCount);
    *instance = INSTANCE;
    return VK_SUCCESS;
}
VKAPI_ATTR void VKAPI_CALL vkDestroyInstance(VkInstance instance, const VkAllocationCallbacks *allocator) {
    CHECK(!allocator && instance == INSTANCE);
    ++destroys;
}
VKAPI_ATTR VkResult VKAPI_CALL vkEnumeratePhysicalDevices(VkInstance instance, uint32_t *count, VkPhysicalDevice *devices) {
    CHECK(instance == INSTANCE);
    if (!devices) {
        *count = device_count;
        return VK_SUCCESS;
    }
    CHECK(*count == device_count);
    if (++fills == 1) return VK_INCOMPLETE;
    for (uint32_t i = 0; i < *count; ++i) devices[i] = DEVICE(i + 1);
    return fill_result;
}
VKAPI_ATTR void VKAPI_CALL vkGetPhysicalDeviceProperties(VkPhysicalDevice physical, VkPhysicalDeviceProperties *props) {
    CHECK((uintptr_t)physical >= 1 && (uintptr_t)physical <= 3);
    /* Identical names and driver versions must never decide admission. */
    *props = (VkPhysicalDeviceProperties){.deviceName = "same name", .driverVersion = 1};
    ++reports;
}
VKAPI_ATTR void VKAPI_CALL vkGetPhysicalDeviceFeatures(VkPhysicalDevice physical, VkPhysicalDeviceFeatures *features) {
    *features = (VkPhysicalDeviceFeatures){.textureCompressionBC = physical == DEVICE(1)};
}
VKAPI_ATTR void VKAPI_CALL vkGetPhysicalDeviceFormatProperties(VkPhysicalDevice physical, VkFormat format,
                                                               VkFormatProperties *props) {
    CHECK(format >= BC_FIRST && format <= BC_LAST);
    *props = (VkFormatProperties){.linearTilingFeatures = all};
    if (physical == DEVICE(1)) props->optimalTilingFeatures = UINT32_MAX;
    if (physical == DEVICE(2) && (format == VK_FORMAT_BC3_UNORM_BLOCK || format == VK_FORMAT_BC6H_SFLOAT_BLOCK))
        props->optimalTilingFeatures = all;
}
VKAPI_ATTR VkResult VKAPI_CALL vkGetPhysicalDeviceImageFormatProperties(VkPhysicalDevice physical,
        VkFormat format, VkImageType type, VkImageTiling tiling, VkImageUsageFlags usage,
        VkImageCreateFlags flags, VkImageFormatProperties *props) {
    CHECK(physical != DEVICE(3) && format >= BC_FIRST && format <= BC_LAST);
    CHECK(type == VK_IMAGE_TYPE_2D && tiling == VK_IMAGE_TILING_OPTIMAL && !flags);
    CHECK(usage == (VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT));
    if (physical == DEVICE(2) && format == VK_FORMAT_BC6H_SFLOAT_BLOCK) return VK_ERROR_FORMAT_NOT_SUPPORTED;
    *props = (VkImageFormatProperties){{UINT32_MAX,UINT32_MAX,1},32,1,VK_SAMPLE_COUNT_1_BIT,max_bytes};
    return VK_SUCCESS;
}

static int usable(VkFormat format, uint32_t width, uint32_t height, uint32_t levels) {
    return rd_bc_sampled_2d(DEVICE(1), vkGetPhysicalDeviceImageFormatProperties, format, all, width, height, levels);
}

int main(void) {
    CHECK(caps_main() == 0 && reports == 3 && destroys == 1 && fills == 2);
    CHECK(report_device(DEVICE(1), 0) == 0xffff);
    CHECK(report_device(DEVICE(2), 1) == 0x40);
    CHECK(report_device(DEVICE(3), 2) == 0);
    fill_result = VK_INCOMPLETE;
    CHECK(enumerate(INSTANCE) == VK_INCOMPLETE && reports == 6 && fills == 5);
    fill_result = VK_ERROR_DEVICE_LOST;
    CHECK(enumerate(INSTANCE) == VK_ERROR_DEVICE_LOST && reports == 6);
    device_count = 0;
    CHECK(enumerate(INSTANCE) != VK_SUCCESS);
    CHECK(!usable(VK_FORMAT_R8G8B8A8_UNORM, 4, 4, 1));
    CHECK(!usable(VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK, 4, 4, 1));
    CHECK(!usable(BC_FIRST, 4, 4, 4));
    CHECK(!usable(BC_FIRST, 4, 4, 33));
    CHECK(!rd_bc_sampled_2d(DEVICE(1), NULL, BC_FIRST, all, 4, 4, 1));
    for (int i = 0; i < 16; ++i) {
        VkFormat format = (VkFormat)(BC_FIRST + i);
        /* 17x9, 8x4, 4x2, 2x1, 1x1 occupy 15+2+1+1+1 complete blocks. */
        max_bytes = 20 * ((i < 4 || i == 8 || i == 9) ? 8 : 16);
        CHECK(usable(format, 17, 9, 5));
        --max_bytes;
        CHECK(!usable(format, 17, 9, 5));
    }
    max_bytes = UINT64_MAX;
    CHECK(!usable(BC_LAST, UINT32_MAX, UINT32_MAX, 1));
    CHECK(usable(BC_FIRST, UINT32_MAX, 1, 32));
    printf("BC_CAPS_OK devices=3 formats=16 checks=%u\n", checks);
    return 0;
}
