# Mali g24p0 进程私有 Vulkan BC 垫片

`run-g24-bc.sh` 给选定的游戏进程挂载 Vulkan 驱动代理（ICD）。代理读取设备自带的 Mali 驱动。启动脚本核对整份驱动的 SHA-256，并保留用户选定的其他 ICD。只要新旧 ICD 变量中有一项指定其他驱动，或者存在追加、筛选、禁用列表，就原样交给调用方。驱动指纹不匹配、私有组件缺失时也保留原选择。内核属性截断、重复或某一解码器位缺失时，代理不为相应格式补报支持。Vulkan 窗口呈现仍使用项目自己的 WSI 路径。

RG VITA Pro 的 Mali-G52 g24p0 使用同块几何、同块字节数的 ETC2/EAC 格式完成图像分配和压缩块搬运。代理在发布 BC 视图前核对原采样格式，再把该视图的采样格式设为对应的 BC 解码器。驱动身份由完整指纹和构造入口地址确定，逐格式能力由内核的纹理解码器位图确认。同一版用户态驱动可用在有不同解码能力的 SoC 上。[Mesa 对硬件差异的说明](https://docs.mesa3d.org/drivers/panfrost/texcomp.html)

本配置在该设备上实现 BC1 至 BC7 的 16 个 Vulkan 格式。范围是单层、单采样、最优平铺的二维纹理，支持采样、缓冲区上传、同格式图像复制及原始块回读。图像要求不可变格式。BC6H 的缺省 alpha 遵循 RGB 纹理语义，显式通道重映射仍有效。总开关 `textureCompressionBC` 由原驱动报告，它还要求 BC 格式支持源图像 blit。数组、立方体、共享内存、可变格式视图和 blit 要独立验证。[Vulkan 压缩能力](https://docs.vulkan.org/refpages/latest/refpages/source/VkPhysicalDeviceFeatures.html)

在 [vulkan_bc](../../README.md) 根目录使用 `make g24` 单独生成原有三件套，文件名及脚本参数保持不变。可以对比同一台设备直接运行和挂载后的逐格式结果。默认构建只生成通用探针。

```sh
make portable g24 OUTPUT=out VULKAN_INCLUDE=/path/to/Vulkan-Headers/include
./out/bc-caps
./out/run-g24-bc.sh ./out/bc-caps
make check OUTPUT=out VULKAN_INCLUDE=/path/to/Vulkan-Headers/include
```

Linux 主机上的 `make check` 包含[多设备能力测试](../../tests/caps_host.c)、[ICD 调用回归](tests/driver_contract.c)和[启动选择回归](tests/test_launcher.py)。它们只使用合成输入。GPU 验收另做下面的严格对照。

探针要求同一版本的 g24 驱动和 Vulkan Loader。它生成测试纹理，做缓冲区上传、图像复制、GPU 采样和字节回读，还会核对单格式查询与未绑定图像内存预估。

```sh
cc -std=c11 -O2 -I/path/to/bcdec shims/mali_g24/tests/probe.c -lvulkan -lm -o /path/to/bundle/probe
glslc shims/mali_g24/tests/sample.comp -o /path/to/bundle/nearest.spv
glslc -DBC_LINEAR shims/mali_g24/tests/sample.comp -o /path/to/bundle/linear.spv
cd /path/to/bundle
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/rk_vk.json ./probe 0 nearest.spv nearest
./run-g24-bc.sh ./probe 1 nearest.spv nearest
./run-g24-bc.sh ./probe 1 linear.spv linear
```

探针使用 NX Loader 中已经登记许可的 `dm/third_party/bcdec/bcdec.h` 计算参考值。本地实验归档附带该头文件和许可证，可以把 `-I/path/to/bcdec` 指向归档中的 `tests/bcdec`。

2026-12-11 在 RG VITA Pro 验证了全部 16 种 BC 格式的原块回读、同格式 GPU 图像复制和采样。测试包括非整块尺寸、mip 0 和 3、最近点与线性过滤、BC4/5 的负数、BC6H 的 14 种编码模式及显式 alpha 通道映射、BC7 的 8 种模式。ETC2 和 ASTC 对照输出一致。NX CPU 解码的 RGB BC1 alpha 和 BC4/5 SNORM 端点也有独立的固定像素回归。

## 现有素材处理

- BC 直传保留原编码，适用于硬件能解码、应用也能上传原始块的设备。压缩能力确认后，可以让预处理保留合格的原素材。
- Unity 的 ASTC 分档、ETC2 转码及 NS 的 ASTC 块大小调整在资源准备阶段决定格式和画质。游戏运行阶段可以使用设备支持的压缩输出。[Unity 资源工具](../../../../../../tools/README.md) · [NX ASTC 分块工具](../../../../../project/nx_loader/dm/linux/prepare_astc_blocks.py)
- SquashFS、zlib 和着色器程序去重针对文件或 CPU 侧的副本。驱动上传阶段接触的是已经解包的纹理数据。

## 调用位置

| 入口 | 挂载位置和实测范围 |
| --- | --- |
| Unity Loader | Vulkan 后端从 `libvulkan.so.1` 选择 ICD。图形配置选好驱动和 WSI 后，可由同一脚本启动 Loader。RG VITA Pro 的原生及私有 WSI 预检均通过。纹理收益取决于游戏实际走 Vulkan 并提交 BC；现有 GLES 游戏走自己的渲染链。 |
| NX Loader | 在最终的 Vulkan 宿主命令外挂载。94012 C197 以隔离存档进到营地并确认装载该库。94012 的 Vulkan 宿主可用 `DM_LINUX_NATIVE_BC=1` 直传符合采样条件的二维 BC。需要写入或特殊视图时，沿用 NVN 的解压路径。[94012 上传边界](../../../../../project/nx_loader/dm/linux/d2r/README.md) |
| Wine Loader | Vulkan 或 DXVK 进程可通过私有执行环境选择同样的 ICD 接口。Je-Wine 当前登记的是 MiniLoong RK3566 / LoongOS 1.4.0.36；该掌机和驱动需独立配置并通过游戏验收。对实际通过 DXVK 的 D3D 游戏，还需核对格式和视图选择。 |
