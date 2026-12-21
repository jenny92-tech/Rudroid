/* First-party Rudroid source. See the repository LICENSE. */
#define _GNU_SOURCE
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <vulkan/vulkan.h>

#define BCDEC_IMPLEMENTATION
#define BCDEC_BC4BC5_PRECISE
#include "bcdec.h"

#define OK(call) do { VkResult status = (call); if (status != VK_SUCCESS) { fprintf(stderr, "%s: %d\n", #call, status); exit(1); } } while (0)
#define REQUIRE(value) do { if (!(value)) { fprintf(stderr, "check failed at %d: %s\n", __LINE__, #value); exit(1); } } while (0)
static VkPhysicalDevice physical;
static VkDevice device;
static VkPhysicalDeviceMemoryProperties memory_properties;
static VkQueue queue;
static VkCommandPool pool;
static VkDescriptorSetLayout descriptors;
static VkPipelineLayout layout;
static VkPipeline pipeline;


typedef struct { VkBuffer buffer; VkDeviceMemory memory; void *map; } HostBuffer;

static VkDeviceMemory allocate(VkMemoryRequirements requirements, VkMemoryPropertyFlags flags) {
    for (uint32_t i = 0; i < memory_properties.memoryTypeCount; ++i) {
        if (!(requirements.memoryTypeBits & (1u << i))) continue;
        if ((memory_properties.memoryTypes[i].propertyFlags & flags) != flags) continue;
        VkMemoryAllocateInfo info = {
            .sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
            .allocationSize = requirements.size, .memoryTypeIndex = i
        };
        VkDeviceMemory memory;
        OK(vkAllocateMemory(device, &info, NULL, &memory));
        return memory;
    }
    fprintf(stderr, "no memory type flags=%u\n", flags);
    exit(1);
}

static HostBuffer buffer(VkDeviceSize size, VkBufferUsageFlags usage) {
    HostBuffer result;
    VkBufferCreateInfo info = {.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO, .size = size, .usage = usage};
    OK(vkCreateBuffer(device, &info, NULL, &result.buffer));
    VkMemoryRequirements requirements;
    vkGetBufferMemoryRequirements(device, result.buffer, &requirements);
    result.memory = allocate(requirements, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
    OK(vkBindBufferMemory(device, result.buffer, result.memory, 0));
    OK(vkMapMemory(device, result.memory, 0, size, 0, &result.map));
    return result;
}

static void free_buffer(HostBuffer buffer) {
    vkUnmapMemory(device, buffer.memory);
    vkDestroyBuffer(device, buffer.buffer, NULL);
    vkFreeMemory(device, buffer.memory, NULL);
}

typedef struct {
    const char *name;
    VkFormat format;
    unsigned bytes;
    unsigned family;
    int signed_samples;
    int srgb;
} TestFormat;

enum { RGBA8 = 0, ETC2 = 8, ASTC = 9 };

static const TestFormat stock_tests[] = {
    {"RGBA8", VK_FORMAT_R8G8B8A8_UNORM, 4, RGBA8, 0, 0},
    {"ETC2", VK_FORMAT_ETC2_R8G8B8A8_UNORM_BLOCK, 16, ETC2, 0, 0},
    {"ASTC", VK_FORMAT_ASTC_4x4_UNORM_BLOCK, 16, ASTC, 0, 0},
    {"ASTC-sRGB", VK_FORMAT_ASTC_4x4_SRGB_BLOCK, 16, ASTC, 0, 1},
};

static const TestFormat bc_tests[] = {
    {"BC1-RGB", VK_FORMAT_BC1_RGB_UNORM_BLOCK, 8, 1, 0, 0},
    {"BC1-RGB-sRGB", VK_FORMAT_BC1_RGB_SRGB_BLOCK, 8, 1, 0, 1},
    {"BC1-RGBA", VK_FORMAT_BC1_RGBA_UNORM_BLOCK, 8, 1, 0, 0},
    {"BC1-RGBA-sRGB", VK_FORMAT_BC1_RGBA_SRGB_BLOCK, 8, 1, 0, 1},
    {"BC2", VK_FORMAT_BC2_UNORM_BLOCK, 16, 2, 0, 0},
    {"BC2-sRGB", VK_FORMAT_BC2_SRGB_BLOCK, 16, 2, 0, 1},
    {"BC3", VK_FORMAT_BC3_UNORM_BLOCK, 16, 3, 0, 0},
    {"BC3-sRGB", VK_FORMAT_BC3_SRGB_BLOCK, 16, 3, 0, 1},
    {"BC4-UNORM", VK_FORMAT_BC4_UNORM_BLOCK, 8, 4, 0, 0},
    {"BC4-SNORM", VK_FORMAT_BC4_SNORM_BLOCK, 8, 4, 1, 0},
    {"BC5-UNORM", VK_FORMAT_BC5_UNORM_BLOCK, 16, 5, 0, 0},
    {"BC5-SNORM", VK_FORMAT_BC5_SNORM_BLOCK, 16, 5, 1, 0},
    {"BC6H-UFLOAT", VK_FORMAT_BC6H_UFLOAT_BLOCK, 16, 6, 0, 0},
    {"BC6H-SFLOAT", VK_FORMAT_BC6H_SFLOAT_BLOCK, 16, 6, 1, 0},
    {"BC7", VK_FORMAT_BC7_UNORM_BLOCK, 16, 7, 0, 0},
    {"BC7-sRGB", VK_FORMAT_BC7_SRGB_BLOCK, 16, 7, 0, 1},
};

static void make_block(const TestFormat *test, unsigned index, uint8_t *block) {
    if (test->family == ETC2) {
        /* Opaque alpha followed by an ETC2 block with all index bits zero. */
        memset(block, 0, 16);
        block[0] = 255;
        return;
    }
    if (test->family == ASTC) {
        static const uint8_t red[] = {0xfc, 0xfd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
                                    0xff, 0xff, 0, 0, 0, 0, 0xff, 0xff};
        memcpy(block, red, sizeof(red));
        return;
    }
    uint32_t rng = 0x2eb7ca7du + index * 0x79152d5u;
    for (unsigned i = 0; i < test->bytes; ++i) {
        rng ^= rng << 13;
        rng ^= rng >> 17;
        rng ^= rng << 5;
        block[i] = (uint8_t)rng;
    }
    if (test->family == 6) {
        /* Select all fourteen BC6H modes, retaining varied endpoints and indices. */
        static const uint8_t modes[] = {0, 1, 2, 6, 10, 14, 18, 22, 26, 30, 3, 7, 11, 15};
        unsigned mode = modes[index % (sizeof(modes) / sizeof(modes[0]))];
        unsigned mask = mode < 2 ? 3 : 31;
        block[0] = (uint8_t)((block[0] & ~mask) | mode);
    }
    if (test->family == 7) {
        unsigned mode = index % 8;
        unsigned prefix = 1u << mode;
        block[0] = (uint8_t)((block[0] & ~(prefix - 1)) | prefix);
    }
}

static float srgb_to_linear(float value) {
    return value <= 0.04045f ? value / 12.92f : powf((value + 0.055f) / 1.055f, 2.4f);
}

static void decode_block(const TestFormat *test, const uint8_t *block, float rgba[16][4]) {
    if (test->family == RGBA8) {
        for (unsigned c = 0; c < 4; ++c) rgba[0][c] = block[c] / 255.0f;
        return;
    }
    if (test->family == ETC2 || test->family == ASTC) {
        for (unsigned i = 0; i < 16; ++i) {
            float etc = 2.0f / 255.0f;
            rgba[i][0] = test->family == ETC2 ? etc : 1.0f;
            rgba[i][1] = rgba[i][2] = test->family == ETC2 ? etc : 0.0f;
            rgba[i][3] = 1.0f;
        }
        return;
    }
    _Alignas(16) uint8_t unorm[16][4];
    float channels[16 * 3];
    unsigned components = 0;
    switch (test->family) {
    case 1: bcdec_bc1(block, unorm, 16); break;
    case 2: bcdec_bc2(block, unorm, 16); break;
    case 3: bcdec_bc3(block, unorm, 16); break;
    case 4: bcdec_bc4_float(block, channels, 4, test->signed_samples); components = 1; break;
    case 5: bcdec_bc5_float(block, channels, 8, test->signed_samples); components = 2; break;
    case 6: bcdec_bc6h_float(block, channels, 12, test->signed_samples); components = 3; break;
    case 7: bcdec_bc7(block, unorm, 16); break;
    default: abort();
    }
    for (unsigned i = 0; i < 16; ++i) {
        for (unsigned c = 0; c < 4; ++c) {
            if (components) {
                rgba[i][c] = c < components ? channels[i * components + c] : c == 3 ? 1.0f : 0.0f;
            } else {
                float value = unorm[i][c] / 255.0f;
                rgba[i][c] = test->srgb && c < 3 ? srgb_to_linear(value) : value;
                if (c == 3 && (test->format == VK_FORMAT_BC1_RGB_UNORM_BLOCK || test->format == VK_FORMAT_BC1_RGB_SRGB_BLOCK))
                    rgba[i][c] = 1.0f;
            }
        }
    }
}

static unsigned test_mip;
static int linear_sampling;
static int swizzle_source_alpha;

static void check_image(const TestFormat *test, unsigned width, unsigned height) {
    const char *name = test->name;
    VkFormat format = test->format;
    uint32_t image_usage = VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT;
    VkImageFormatProperties support;
    OK(vkGetPhysicalDeviceImageFormatProperties(physical, format, VK_IMAGE_TYPE_2D,
       VK_IMAGE_TILING_OPTIMAL, image_usage, 0, &support));
    REQUIRE((width << test_mip) <= support.maxExtent.width && (height << test_mip) <= support.maxExtent.height);
    VkPhysicalDeviceImageFormatInfo2 image_query = {
        .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_IMAGE_FORMAT_INFO_2,
        .format = format, .type = VK_IMAGE_TYPE_2D, .tiling = VK_IMAGE_TILING_OPTIMAL, .usage = image_usage
    };
    VkImageFormatProperties2 support2 = {.sType = VK_STRUCTURE_TYPE_IMAGE_FORMAT_PROPERTIES_2};
    OK(vkGetPhysicalDeviceImageFormatProperties2(physical, &image_query, &support2));
    REQUIRE(support.maxExtent.width == support2.imageFormatProperties.maxExtent.width);
    REQUIRE(support.maxMipLevels == support2.imageFormatProperties.maxMipLevels);
    VkFormatProperties basic;
    vkGetPhysicalDeviceFormatProperties(physical, format, &basic);
    VkFormatProperties3 features3 = {.sType = VK_STRUCTURE_TYPE_FORMAT_PROPERTIES_3};
    VkFormatProperties2 extended = {.sType = VK_STRUCTURE_TYPE_FORMAT_PROPERTIES_2, .pNext = &features3};
    vkGetPhysicalDeviceFormatProperties2(physical, format, &extended);
    REQUIRE(basic.optimalTilingFeatures == extended.formatProperties.optimalTilingFeatures);
    if (test->family >= 1 && test->family <= 7) {
        REQUIRE(features3.optimalTilingFeatures == basic.optimalTilingFeatures);
        REQUIRE(basic.optimalTilingFeatures & VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT);
        REQUIRE(!(basic.optimalTilingFeatures & VK_FORMAT_FEATURE_BLIT_SRC_BIT));
        image_query.flags = VK_IMAGE_CREATE_MUTABLE_FORMAT_BIT;
        REQUIRE(vkGetPhysicalDeviceImageFormatProperties2(physical, &image_query, &support2)
                == VK_ERROR_FORMAT_NOT_SUPPORTED);
        REQUIRE(support2.imageFormatProperties.maxExtent.width == 0);
    }
    VkImageCreateInfo image_info = {
        .sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO, .imageType = VK_IMAGE_TYPE_2D,
        .format = format, .extent = {width << test_mip, height << test_mip, 1}, .mipLevels = test_mip + 1, .arrayLayers = 1,
        .samples = VK_SAMPLE_COUNT_1_BIT, .tiling = VK_IMAGE_TILING_OPTIMAL, .usage = image_usage
    };
    VkDeviceImageMemoryRequirements unbound = {
        .sType = VK_STRUCTURE_TYPE_DEVICE_IMAGE_MEMORY_REQUIREMENTS, .pCreateInfo = &image_info
    };
    VkMemoryRequirements2 preflight = {.sType = VK_STRUCTURE_TYPE_MEMORY_REQUIREMENTS_2};
    vkGetDeviceImageMemoryRequirements(device, &unbound, &preflight);
    VkImage image;
    OK(vkCreateImage(device, &image_info, NULL, &image));
    VkMemoryRequirements requirements;
    vkGetImageMemoryRequirements(device, image, &requirements);
    REQUIRE(preflight.memoryRequirements.size == requirements.size);
    VkDeviceMemory image_memory = allocate(requirements, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
    OK(vkBindImageMemory(device, image, image_memory, 0));
    VkImage copy_source;
    OK(vkCreateImage(device, &image_info, NULL, &copy_source));
    VkDeviceMemory copy_memory = allocate(requirements, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
    OK(vkBindImageMemory(device, copy_source, copy_memory, 0));
    VkImageSubresourceRange full = {VK_IMAGE_ASPECT_COLOR_BIT, test_mip, 1, 0, 1};
    VkImageViewCreateInfo view_info = {
        .sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO, .image = image, .viewType = VK_IMAGE_VIEW_TYPE_2D,
        .format = format, .subresourceRange = full
    };
    if (swizzle_source_alpha) {
        view_info.components = (VkComponentMapping){
            VK_COMPONENT_SWIZZLE_A, VK_COMPONENT_SWIZZLE_A, VK_COMPONENT_SWIZZLE_A, VK_COMPONENT_SWIZZLE_R
        };
    }
    VkImageView view;
    OK(vkCreateImageView(device, &view_info, NULL, &view));
    size_t pixel_bytes = (size_t)width * height * 4 * sizeof(float);
    unsigned block_size = test->family == RGBA8 ? 1 : 4;
    size_t upload_bytes = (size_t)((width + block_size - 1) / block_size) *
        ((height + block_size - 1) / block_size) * test->bytes;
    HostBuffer input = buffer(upload_bytes, VK_BUFFER_USAGE_TRANSFER_SRC_BIT);
    HostBuffer output = buffer(pixel_bytes, VK_BUFFER_USAGE_STORAGE_BUFFER_BIT);
    HostBuffer raw = buffer(upload_bytes, VK_BUFFER_USAGE_TRANSFER_DST_BIT);
    float (*expected)[4] = malloc(pixel_bytes);
    REQUIRE(expected);
    uint8_t *block = input.map;
    unsigned index = 0;
    for (unsigned y = 0; y < height; y += block_size) for (unsigned x = 0; x < width; x += block_size) {
        float decoded[16][4];
        make_block(test, index++, block);
        decode_block(test, block, decoded);
        block += test->bytes;
        for (unsigned v = 0; v < block_size && y + v < height; ++v) {
            for (unsigned u = 0; u < block_size && x + u < width; ++u) {
                float *pixel = expected[(y + v) * width + x + u];
                const float *source = decoded[v * block_size + u];
                if (swizzle_source_alpha) {
                    pixel[0] = pixel[1] = pixel[2] = source[3];
                    pixel[3] = source[0];
                } else {
                    memcpy(pixel, source, sizeof(decoded[0]));
                }
            }
        }
    }
    VkSamplerCreateInfo sampler_info = {
        .sType = VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO,
        .minFilter = linear_sampling ? VK_FILTER_LINEAR : VK_FILTER_NEAREST,
        .magFilter = linear_sampling ? VK_FILTER_LINEAR : VK_FILTER_NEAREST,
        .addressModeU = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
        .addressModeV = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
        .addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
        .maxLod = 1
    };
    VkSampler sampler;
    OK(vkCreateSampler(device, &sampler_info, NULL, &sampler));
    VkDescriptorPoolSize sizes[] = {
        {VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 1}, {VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1}
    };
    VkDescriptorPoolCreateInfo descriptor_pool_info = {
        .sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO, .maxSets = 1, .poolSizeCount = 2, .pPoolSizes = sizes
    };
    VkDescriptorPool descriptor_pool;
    OK(vkCreateDescriptorPool(device, &descriptor_pool_info, NULL, &descriptor_pool));
    VkDescriptorSetAllocateInfo descriptor_info = {
        .sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO, .descriptorPool = descriptor_pool,
        .descriptorSetCount = 1, .pSetLayouts = &descriptors
    };
    VkDescriptorSet set;
    OK(vkAllocateDescriptorSets(device, &descriptor_info, &set));
    VkDescriptorImageInfo image_descriptor = {sampler, view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL};
    VkDescriptorBufferInfo storage_descriptor = {output.buffer, 0, pixel_bytes};
    VkWriteDescriptorSet writes[] = {
        {.sType=VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, .dstSet=set, .dstBinding=0, .descriptorCount=1,
         .descriptorType=VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, .pImageInfo=&image_descriptor},
        {.sType=VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, .dstSet=set, .dstBinding=1, .descriptorCount=1,
         .descriptorType=VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, .pBufferInfo=&storage_descriptor}
    };
    vkUpdateDescriptorSets(device, 2, writes, 0, NULL);
    VkCommandBufferAllocateInfo allocate = {
        .sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO, .commandPool = pool,
        .level = VK_COMMAND_BUFFER_LEVEL_PRIMARY, .commandBufferCount = 1
    };
    VkCommandBuffer command;
    OK(vkAllocateCommandBuffers(device, &allocate, &command));
    VkCommandBufferBeginInfo begin = {.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
    OK(vkBeginCommandBuffer(command, &begin));
    VkImageMemoryBarrier image_barrier = {
        .sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER, .srcAccessMask = 0, .dstAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT,
        .oldLayout = VK_IMAGE_LAYOUT_UNDEFINED, .newLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
        .srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED, .dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED,
        .image = image, .subresourceRange = full
    };
    vkCmdPipelineBarrier(command, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT,
                         0, 0, NULL, 0, NULL, 1, &image_barrier);
    VkBufferImageCopy copy = {.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, test_mip, 0, 1}, .imageExtent = {width, height, 1}};
    VkImageMemoryBarrier source_barrier = image_barrier;
    source_barrier.image = copy_source;
    vkCmdPipelineBarrier(command, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT,
                         0, 0, NULL, 0, NULL, 1, &source_barrier);
    vkCmdCopyBufferToImage(command, input.buffer, copy_source, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &copy);
    source_barrier.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
    source_barrier.dstAccessMask = VK_ACCESS_TRANSFER_READ_BIT;
    source_barrier.oldLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL;
    source_barrier.newLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
    vkCmdPipelineBarrier(command, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT,
                         0, 0, NULL, 0, NULL, 1, &source_barrier);
    VkImageCopy image_copy = {
        .srcSubresource = copy.imageSubresource, .dstSubresource = copy.imageSubresource, .extent = copy.imageExtent
    };
    vkCmdCopyImage(command, copy_source, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                   image, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &image_copy);
    image_barrier.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
    image_barrier.dstAccessMask = VK_ACCESS_SHADER_READ_BIT;
    image_barrier.oldLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL;
    image_barrier.newLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
    vkCmdPipelineBarrier(command, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                         0, 0, NULL, 0, NULL, 1, &image_barrier);
    vkCmdBindPipeline(command, VK_PIPELINE_BIND_POINT_COMPUTE, pipeline);
    vkCmdBindDescriptorSets(command, VK_PIPELINE_BIND_POINT_COMPUTE, layout, 0, 1, &set, 0, NULL);
    vkCmdDispatch(command, (width + 7) / 8, (height + 7) / 8, 1);
    image_barrier.srcAccessMask = VK_ACCESS_SHADER_READ_BIT;
    image_barrier.dstAccessMask = VK_ACCESS_TRANSFER_READ_BIT;
    image_barrier.oldLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
    image_barrier.newLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
    vkCmdPipelineBarrier(command, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT,
                         0, 0, NULL, 0, NULL, 1, &image_barrier);
    vkCmdCopyImageToBuffer(command, image, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, raw.buffer, 1, &copy);
    VkMemoryBarrier host = {
        .sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER, .srcAccessMask = VK_ACCESS_SHADER_WRITE_BIT | VK_ACCESS_TRANSFER_WRITE_BIT,
        .dstAccessMask = VK_ACCESS_HOST_READ_BIT
    };
    vkCmdPipelineBarrier(command, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT | VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_HOST_BIT,
                         0, 1, &host, 0, NULL, 0, NULL);
    OK(vkEndCommandBuffer(command));
    VkFenceCreateInfo fence_info = {.sType = VK_STRUCTURE_TYPE_FENCE_CREATE_INFO};
    VkFence fence;
    OK(vkCreateFence(device, &fence_info, NULL, &fence));
    VkSubmitInfo submit = {.sType = VK_STRUCTURE_TYPE_SUBMIT_INFO, .commandBufferCount = 1, .pCommandBuffers = &command};
    OK(vkQueueSubmit(queue, 1, &submit, fence));
    OK(vkWaitForFences(device, 1, &fence, VK_TRUE, 3000000000));
    REQUIRE(memcmp(input.map, raw.map, upload_bytes) == 0);
    size_t mismatches = 0;
    float worst = 0, worst_ratio = 0;
    unsigned negatives = 0, above_one = 0;
    const float (*actual)[4] = output.map;
    for (unsigned y = 0; y < height; ++y) for (unsigned x = 0; x < width; ++x) {
        unsigned index = y * width + x;
        unsigned next = linear_sampling && x + 1 < width ? index + 1 : index;
        for (unsigned c = 0; c < 4; ++c) {
            float value = (expected[index][c] + expected[next][c]) * 0.5f;
            float difference = fabsf(value - actual[index][c]);
            /* HDR filtering rounds to half precision. LDR BC1–3 interpolation
             * can differ by one encoded 8-bit step before sRGB conversion. */
            float tolerance = 0.00015f;
            if (test->family == 6)
                tolerance = fmaxf(0.00002f, fabsf(value) * 0.002f);
            else if (test->family >= 1 && test->family <= 3)
                tolerance = test->srgb ? 0.009f : 0.004f;
            else if (test->family == RGBA8 || test->family == ETC2)
                tolerance = 0.0008f;
            if (value < 0) ++negatives;
            if (value > 1) ++above_one;
            worst = fmaxf(worst, difference);
            worst_ratio = fmaxf(worst_ratio, difference / tolerance);
            if ((!isfinite(actual[index][c]) || difference > tolerance) && ++mismatches <= 8)
                fprintf(stderr, "%s %u,%u.%u expected=%.8g actual=%.8g delta=%.8g\n",
                        name, x, y, c, value, actual[index][c], difference);
        }
    }
    printf("%s mip=%u %ux%u blocks=%zu allocation=%llu mismatches=%zu delta=%.7g tol_ratio=%.7g negatives=%u hdr=%u swizzled=%d\n",
           name, test_mip, width, height, upload_bytes, (unsigned long long)requirements.size,
           mismatches, worst, worst_ratio, negatives, above_one, swizzle_source_alpha);
    free(expected);
    REQUIRE(!mismatches);
    vkDestroyFence(device, fence, NULL);
    vkFreeCommandBuffers(device, pool, 1, &command);
    vkDestroyDescriptorPool(device, descriptor_pool, NULL);
    vkDestroySampler(device, sampler, NULL);
    vkDestroyImageView(device, view, NULL);
    vkDestroyImage(device, image, NULL);
    vkDestroyImage(device, copy_source, NULL);
    vkFreeMemory(device, copy_memory, NULL);
    vkFreeMemory(device, image_memory, NULL);
    free_buffer(raw);
    free_buffer(output);
    free_buffer(input);
}

int main(int argc, char **argv) {
    if (argc != 4) {
        fprintf(stderr, "Usage: %s {0|1} SAMPLE.spv {nearest|linear}\n", argv[0]);
        return 2;
    }
    REQUIRE(strcmp(argv[1], "0") == 0 || strcmp(argv[1], "1") == 0);
    int patched = strcmp(argv[1], "1") == 0;
    linear_sampling = strcmp(argv[3], "linear") == 0;
    REQUIRE(linear_sampling || strcmp(argv[3], "nearest") == 0);
    setvbuf(stdout, NULL, _IOLBF, 0);
    VkApplicationInfo application = {.sType = VK_STRUCTURE_TYPE_APPLICATION_INFO, .apiVersion = VK_API_VERSION_1_3};
    VkInstanceCreateInfo instance_info = {.sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO, .pApplicationInfo = &application};
    VkInstance instance;
    OK(vkCreateInstance(&instance_info, NULL, &instance));
    uint32_t count = 1;
    OK(vkEnumeratePhysicalDevices(instance, &count, &physical));
    REQUIRE(count == 1);
    VkPhysicalDeviceFeatures available;
    vkGetPhysicalDeviceFeatures(physical, &available);
    printf("nativeBC=%u ETC2=%u ASTC=%u\n", available.textureCompressionBC, available.textureCompressionETC2, available.textureCompressionASTC_LDR);
    REQUIRE(!available.textureCompressionBC);
    uint32_t queue_count = 0;
    vkGetPhysicalDeviceQueueFamilyProperties(physical, &queue_count, NULL);
    VkQueueFamilyProperties *families = calloc(queue_count, sizeof(*families));
    REQUIRE(families);
    vkGetPhysicalDeviceQueueFamilyProperties(physical, &queue_count, families);
    uint32_t family = 0;
    while (family < queue_count && !(families[family].queueFlags & VK_QUEUE_COMPUTE_BIT)) ++family;
    REQUIRE(family < queue_count);
    free(families);
    float priority = 1.0f;
    VkDeviceQueueCreateInfo q = {
        .sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO, .queueFamilyIndex = family,
        .queueCount = 1, .pQueuePriorities = &priority
    };
    VkPhysicalDeviceFeatures enabled = {
        .textureCompressionASTC_LDR = available.textureCompressionASTC_LDR,
        .textureCompressionETC2 = available.textureCompressionETC2
    };
    VkDeviceCreateInfo device_info = {
        .sType = VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, .queueCreateInfoCount = 1,
        .pQueueCreateInfos = &q, .pEnabledFeatures = &enabled
    };
    OK(vkCreateDevice(physical, &device_info, NULL, &device));
    vkGetPhysicalDeviceMemoryProperties(physical, &memory_properties);
    vkGetDeviceQueue(device, family, 0, &queue);
    VkCommandPoolCreateInfo command_pool_info = {
        .sType = VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO, .queueFamilyIndex = family
    };
    OK(vkCreateCommandPool(device, &command_pool_info, NULL, &pool));
    VkDescriptorSetLayoutBinding bindings[] = {
        {.binding=0, .descriptorType=VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
         .descriptorCount=1, .stageFlags=VK_SHADER_STAGE_COMPUTE_BIT},
        {.binding=1, .descriptorType=VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,
         .descriptorCount=1, .stageFlags=VK_SHADER_STAGE_COMPUTE_BIT}
    };
    VkDescriptorSetLayoutCreateInfo descriptors_info = {
        .sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO, .bindingCount = 2, .pBindings = bindings
    };
    OK(vkCreateDescriptorSetLayout(device, &descriptors_info, NULL, &descriptors));
    VkPipelineLayoutCreateInfo layout_info = {
        .sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO, .setLayoutCount = 1, .pSetLayouts = &descriptors
    };
    OK(vkCreatePipelineLayout(device, &layout_info, NULL, &layout));
    FILE *f = fopen(argv[2], "rb");
    REQUIRE(f);
    REQUIRE(fseek(f, 0, SEEK_END) == 0);
    long size = ftell(f);
    REQUIRE(size > 0 && size % 4 == 0);
    rewind(f);
    uint32_t *code = malloc((size_t)size);
    REQUIRE(code && fread(code, 1, (size_t)size, f) == (size_t)size);
    fclose(f);
    VkShaderModuleCreateInfo shader_info = {
        .sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO, .codeSize = (size_t)size, .pCode = code
    };
    VkShaderModule shader;
    OK(vkCreateShaderModule(device, &shader_info, NULL, &shader));
    free(code);
    VkComputePipelineCreateInfo pipeline_info = {
        .sType = VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO, .layout = layout,
        .stage = {.sType=VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
                  .stage=VK_SHADER_STAGE_COMPUTE_BIT, .module=shader, .pName="main"}
    };
    OK(vkCreateComputePipelines(device, VK_NULL_HANDLE, 1, &pipeline_info, NULL, &pipeline));
    for (unsigned i = 0; i < sizeof(bc_tests) / sizeof(bc_tests[0]); ++i) {
        const TestFormat *test = &bc_tests[i];
        VkFormatProperties properties;
        vkGetPhysicalDeviceFormatProperties(physical, test->format, &properties);
        REQUIRE(!!(properties.optimalTilingFeatures & VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT) == patched);
        if (patched) {
            test_mip = 0;
            check_image(test, 33, 29);
            test_mip = 3;
            check_image(test, 33, 29);
            if (test->family == 6) {
                swizzle_source_alpha = 1;
                check_image(test, 33, 29);
                swizzle_source_alpha = 0;
            }
        }
    }
    test_mip = 0;
    for (unsigned i = 0; i < sizeof(stock_tests) / sizeof(stock_tests[0]); ++i)
        check_image(&stock_tests[i], 33, 29);
    vkDestroyPipeline(device, pipeline, NULL);
    vkDestroyShaderModule(device, shader, NULL);
    vkDestroyPipelineLayout(device, layout, NULL);
    vkDestroyDescriptorSetLayout(device, descriptors, NULL);
    vkDestroyCommandPool(device, pool, NULL);
    vkDestroyDevice(device, NULL);
    vkDestroyInstance(instance, NULL);
    return 0;
}
