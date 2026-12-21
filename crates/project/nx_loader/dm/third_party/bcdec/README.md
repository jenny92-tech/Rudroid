来源：https://github.com/iOrange/bcdec 提交 80859ed（版本 0.985）。本地修改使 BC4/BC5 的 SNORM 端点显式使用有符号字节，兼容默认 char 为无符号的编译目标。BC6H 的符号扩展与浮点符号位使用有界或无符号运算。BC7 在处理 P 位前初始化缺省 alpha。BC1–3 以字节写入颜色，支持未对齐的行首。回归见 `dm/linux/tests/compressed_update.c`。许可见 LICENSE（MIT 或公有领域二选一）。
用途：不支持 BC 压缩格式的显卡上，翻译层把 BC 贴图在 CPU 上解压（dm/gfx/tex/nvn_bcdec.c）。
