# Android NDK 视频播放原型

`prototype/` 保存可选的 C 实现、构建脚本和解码回归。它由 Unity 加载器进程加载，通过 Rudroid 的 ELF 服务注册 NDK 接口，尚未实现 Rust Capability 的 descriptor。相邻的 [media_fallback](../media_fallback/src/lib.rs) 负责解码不可用时的回退。

插件为通过 `dlopen("libmediandk.so")` 读取本地 MP4 的客体提供 Android NDK 接口子集。每个 Extractor 维护有界的文件视图和一个压缩包，复制描述符后用 pread 读取，不移动调用者的文件位置。支持 H.264 8 位 YUV420 和单声道或双声道 AAC。宿主游戏仍负责时钟、显示、声音混合、跳过和转场。

- `plugin.c` 通过 Rudroid 的公开 ELF 注册接口安装客体库。播放入口首次调用时才装入 `decoder.so`。库映射在会话内保留，停止时释放每路解码状态，删除 Extractor 时关闭私有描述符。
- `guest.c` 与 `api.h` 约定来宾入口及签名，`keys.h` 提供具有正确间接层级的数据符号。宿主不替换系统库。
- `decoder.c` 仅支持同步缓冲模式。每个解码器最多借出一个输入和一个输出，视频单线程，上限 1920×1088，I420 色度按偶数行列对齐。输入包上限视频 2 MiB、音频 64 KiB。这些限制不包括 FFmpeg 内部参考帧、驱动或引擎分配。由调用者串行管理同一对象。
- 不支持 Android Surface、编码、加密媒体、网络、任意 MIME 或所有 seek 模式。请只对已确认使用对应接口、且片源匹配的包启用。不能与第二个同名来宾库并用。Android 原有 media_fallback 为其他请求保留。

## 制备

以下命令从 Rudroid 仓库根目录运行。原型独立构建，未纳入 Rust Kit。安装时保留游戏目录里的 `media/` 路径。

### 多设备包优先使用内置解码器

在 AArch64 Linux 上使用 GCC、GNU make、binutils、tar 和 xz。下载 [FFmpeg 6.1.7 源码](https://ffmpeg.org/releases/ffmpeg-6.1.7.tar.xz)，按[上游说明](https://ffmpeg.org/download.html)校验签名。脚本还会校验固定 SHA-256，输出目录必须尚不存在。

```sh
out=crates/capability/android/media/prototype/out
sh crates/capability/android/media/prototype/build-portable.sh "$HOME/Downloads/ffmpeg-6.1.7.tar.xz" "$out"
python3 crates/scripts/linux_abi.py --dir "$out/media" --max-glibc 2.28
MEDIA_STRESS=1 "$out/media/decode-test" FILE OFFSET LENGTH FRAMES
```

只暂存 `$out/media` 中三个 .so。解码器私有静态链接 FFmpeg 的 MOV/MP4 解复用和 H.264、AAC 解码子集，外部符号隐藏。不探测系统 FFmpeg，也不需要命令行程序或同主版本共享库。libm_compat.c 选择 AArch64 glibc 2.17 已有的四个函数版本，仍须对最终产物做 ABI 审计。仅解码器免除系统 FFmpeg 依赖，启动器、音频和图形运行环境仍要满足目标要求。

保留 [FFmpeg](https://ffmpeg.org/) 的许可说明和 LGPL 2.1 文本。交付时随附同版源码包、构建脚本、插件源代码和 `$out/relink` 中的可重链接对象与配置。替换 FFmpeg 时可在解开的源码目录执行脚本中的 configure 和 make 命令，然后用其中的 cc -shared 命令链接保留的两个 .o 与新生成的三个 .a。复测后重新核定 SHA-256。源码和重链接材料无需装到掌机。

### 仅用于具备匹配共享库的环境

在 ARM64 Linux 上使用目标系统对应的 FFmpeg 开发头与共享库。交叉构建可在 make 中指定 CC、FFMPEG_CFLAGS 和 FFMPEG_LIBS。测试所用 FFmpeg 6.0.1 的主版本为 avcodec 60、avformat 60、avutil 58。该动态构建不包含 FFmpeg。更换 ABI 后重新编译并验证，不能用跨版本软链接冒充。

```sh
make -C crates/capability/android/media/prototype OUT=build all build/decode-test
python3 crates/scripts/linux_abi.py --dir crates/capability/android/media/prototype/build --max-glibc 2.28
```

含 MediaCodecInfo 颜色常量的 android_base 使用上述默认构建。旧 kit 缺少常量且提供 TypeRegistry.defineField 时，在独立输出目录构建 `make -C crates/capability/android/media/prototype OUT=legacy-build LEGACY_CODEC_FIELDS=1`。该兼容层仅在 Android 窗口交接时借用 JNIEnv 发布颜色字段并转发原窗口调用。它不创建显示表面，不改驱动。

## 部署

Launcher Pack 的 stage_rudroid_runtime.py 可选参数 `--media DIR --media-lock FILE` 接收三个库的目录和外部核定的 JSON 对象，键为 plugin.so、libmediandk.so、decoder.so，值为各文件的小写 SHA-256。部署到 unityloader 旁的 media/，与 rudroid.runtime/ 分开。插件仅在普通游戏子进程启用，独立 Weston 启动器未接入。RUDROID_MEDIA=0 可关闭加载。恢复原始行为还应使用原始 Player。

## Unity 适配与回归

部分 Unity Android Player 在 GLES 下请求 SurfaceTexture。对已验指纹的 2020.2.2f1 用 `python3 tools/unity_video.py ORIGINAL NEW` 生成制备副本，只改 AndroidVideoMedia 的输出选择。未知二进制拒绝写入。此适配与标题、分辨率和驱动无关。使用新文件作为暂存包内的 lib/arm64-v8a/libunity.so，保留玩家原件。

用 `MEDIA_STRESS=1 crates/capability/android/media/prototype/build/decode-test FILE OFFSET LENGTH FRAMES` 验证轨道 0 为视频、1 为音频的已知双轨样本。测试包括文件范围、描述符所有权、队列背压、EOS、提前停止、完整帧数和反复释放。2026-12-15 在 RG VITA Pro 上核对《空洞骑士》普通版及 Dan Cooper 版的开场、转场及普通版跳过。TrimUI A523 在普通版上另验证了前两段 480×270 过场连续播完并进入关卡。其他片段未逐段实机触发。
