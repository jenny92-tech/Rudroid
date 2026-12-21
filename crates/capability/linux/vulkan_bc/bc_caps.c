/* First-party Rudroid source. See the repository LICENSE. */
// INPUT: Devices visible through the caller's Vulkan loader.
// OUTPUT: Eligibility of each BC format for a single sampled 4x4 block.
// POS: Read-only capability probe. No device creation, WSI or driver override.
#include "bc_sampling.h"
#include <stdio.h>
#include <stdlib.h>

#define BC_FIRST VK_FORMAT_BC1_RGB_UNORM_BLOCK
#define BC_LAST VK_FORMAT_BC7_SRGB_BLOCK
static const char *const names[] = {
    "BC1_RGB_UNORM", "BC1_RGB_SRGB", "BC1_RGBA_UNORM", "BC1_RGBA_SRGB",
    "BC2_UNORM", "BC2_SRGB", "BC3_UNORM", "BC3_SRGB",
    "BC4_UNORM", "BC4_SNORM", "BC5_UNORM", "BC5_SNORM",
    "BC6H_UFLOAT", "BC6H_SFLOAT", "BC7_UNORM", "BC7_SRGB",
};
_Static_assert(sizeof(names) / sizeof(names[0]) == BC_LAST - BC_FIRST + 1, "BC format list");

static unsigned report_device(VkPhysicalDevice device, uint32_t index) {
    VkPhysicalDeviceProperties properties;
    VkPhysicalDeviceFeatures features;
    vkGetPhysicalDeviceProperties(device, &properties);
    vkGetPhysicalDeviceFeatures(device, &features);
    printf("device=%u name=\"%s\" driver=%#x textureCompressionBC=%u extent=4x4 levels=1\n",
           index, properties.deviceName, properties.driverVersion, features.textureCompressionBC);
    unsigned mask = 0;
    for (int i = 0; i <= BC_LAST - BC_FIRST; ++i) {
        VkFormat format = (VkFormat)(BC_FIRST + i);
        VkFormatProperties caps;
        vkGetPhysicalDeviceFormatProperties(device, format, &caps);
        int eligible = rd_bc_sampled_2d(device, vkGetPhysicalDeviceImageFormatProperties,
            format, caps.optimalTilingFeatures, 4, 4, 1);
        if (eligible) mask |= 1u << i;
        printf("device=%u format=%s optimal=%#x eligible=%d\n", index, names[i],
               caps.optimalTilingFeatures, eligible);
    }
    printf("device=%u eligible_mask=0x%04x\n", index, mask);
    return mask;
}

static VkResult enumerate(VkInstance instance) {
    /* Device lists can change between the count and fill calls. Never publish
     * a partial inventory as if it were the complete system. */
    for (int attempt = 0; attempt < 3; ++attempt) {
        uint32_t count = 0;
        VkResult status = vkEnumeratePhysicalDevices(instance, &count, NULL);
        if (status != VK_SUCCESS) return status;
        if (!count) return VK_ERROR_INITIALIZATION_FAILED;
        VkPhysicalDevice *devices = calloc(count, sizeof(*devices));
        if (!devices) return VK_ERROR_OUT_OF_HOST_MEMORY;
        status = vkEnumeratePhysicalDevices(instance, &count, devices);
        if (status == VK_SUCCESS) {
            if (!count) status = VK_ERROR_INITIALIZATION_FAILED;
            for (uint32_t i = 0; i < count; ++i) report_device(devices[i], i);
        }
        free(devices);
        if (status != VK_INCOMPLETE) return status;
    }
    return VK_INCOMPLETE;
}

int main(void) {
    VkInstanceCreateInfo info = {.sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO};
    VkInstance instance;
    VkResult status = vkCreateInstance(&info, NULL, &instance);
    if (status == VK_SUCCESS) {
        status = enumerate(instance);
        vkDestroyInstance(instance, NULL);
    }
    if (status != VK_SUCCESS) fprintf(stderr, "BC inventory unavailable (VkResult %d)\n", status);
    return status == VK_SUCCESS ? 0 : 1;
}
