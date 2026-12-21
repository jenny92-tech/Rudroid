# Linux Vulkan BC 纹理

## 先查格式，再选择上传方式

[bc_sampling.h](bc_sampling.h) 的 `rd_bc_sampled_2d` 只接收调用方选定的物理设备、格式特性、查询函数和尺寸。客户端可单独使用这个头文件，无需安装驱动垫片。每张图的判定都限定在最优平铺、单层、单采样、二维、只读采样和原块传输。检查线性过滤、传入和传出、尺寸、mip 层数及载荷下限。全局 `textureCompressionBC` 还包含其他格式和源 blit 等承诺，[逐格式判定](https://docs.vulkan.org/spec/latest/chapters/features.html)可以接纳只满足当前用途的设备。

| 运行条件 | 94012 开启 BC 直传后的行为 |
| --- | --- |
| 当前驱动对这个格式和用途已满足条件 | 直接上传原块，沿用所选驱动 |
| 部分格式可用或尺寸超限 | 合格的直传，其他仍走 CPU 解码 |
| 查询通过，首次图像或视图创建时被拒绝 | 清理尚未发布的资源，按原通道、符号和色彩空间软解重试一次。内存不足、设备丢失仍上报 |
| 存储写入、特殊视图等语义变化 | 由 NVN 从上次上传快照恢复，等在途引用结束再释放原图 |

可单独构建 [bc-caps](bc_caps.c)，列出当前 Vulkan Loader 可见的每张设备和 16 种格式。它查询单个 4×4 块的能力，不创建逻辑设备，也不要求窗口、着色器或指定的 GPU。结果是候选条件。实际图像还要按自身参数查询、创建、采样和回读。枚举失败与成功枚举出零个可用格式分开报告。

```sh
make portable OUTPUT=out VULKAN_INCLUDE=/path/to/Vulkan-Headers/include
./out/bc-caps
make check-portable OUTPUT=out VULKAN_INCLUDE=/path/to/Vulkan-Headers/include
```

## NS、Unity 与 Wine

- [NX 的 94012 后端](../../../project/nx_loader/dm/linux/d2r/README.md)由 `DM_LINUX_NATIVE_BC=1` 显式开启。保留压缩块可以省 CPU 解码和传输字节。直接写上传缓冲可另省一次拷贝。两条路径都需要解开 Switch 显存排布。
- Unity Vulkan、Wine 及 DXVK 可在最终确定驱动和呈现方式后使用相同的进程私有 ICD 接口。是否提交原始 BC、需要哪种视图以及如何回退由各自的客户端负责。这里没有改动它们的默认装载路径。
- 已离线转成 ASTC 或 ETC2 的纹理会按新格式上传。切换 BC 驱动不会恢复原始编码，GLES 也不会经过 Vulkan ICD。

## 可选驱动垫片

把私有 ABI、硬件识别、格式映射、进程启动脚本和针对该驱动的严格对照测试放在独立的 `shims/<driver>/` 下。仅在显式选择时用该垫片启动进程。新驱动需要独立的身份核对、回退路径和采样验证。宿主和通用探针不扫描垫片目录，也不依赖其中的文件。

本目录的默认目标只构建通用探针。`make check` 执行[多设备模拟回归](tests/caps_host.c)，随源码提供 `shims/mali_g24/` 时额外执行该目录中的测试。构建和使用可选的 g24 垫片见该目录的 `README.md`。
