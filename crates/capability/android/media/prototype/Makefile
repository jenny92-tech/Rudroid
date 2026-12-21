# Independent Linux NDK provider. No Rust member or kit identity is generated here.
OUT ?= build
CFLAGS ?= -O2 -Wall -Wextra -Werror -std=c11
FFMPEG_CFLAGS ?= $(shell pkg-config --cflags libavformat libavcodec libavutil)
FFMPEG_LIBS ?= $(shell pkg-config --libs libavformat libavcodec libavutil)
.PHONY: all
all: $(OUT)/plugin.so $(OUT)/decoder.so
$(OUT):
	mkdir -p $@
ifeq ($(LEGACY_CODEC_FIELDS),1)
JNI_DIR ?= ../../jni_vm/tests/fixtures
BRIDGE = -DLEGACY_CODEC_FIELDS -I$(JNI_DIR) legacy.c
endif
$(OUT)/plugin.so: plugin.c legacy.c | $(OUT)
	$(CC) $(CFLAGS) -fPIC -shared -Wl,-z,defs -o $@ $< $(BRIDGE) -ldl -pthread
$(OUT)/decoder.so: decoder.c | $(OUT)
	$(CC) $(CFLAGS) $(FFMPEG_CFLAGS) -fPIC -shared -Wl,-z,defs -o $@ $< $(FFMPEG_LIBS)
all: $(OUT)/libmediandk.so
$(OUT)/decoder.so: api.h
$(OUT)/libmediandk.so: guest.c api.h keys.h | $(OUT)
	$(CC) $(CFLAGS) -fPIC -nostdlib -ffreestanding -shared -Wl,-soname,libmediandk.so -o $@ $<

$(OUT)/decode-test: tests/decode.c api.h $(OUT)/decoder.so
	$(CC) $(CFLAGS) $< -L$(OUT) -l:decoder.so -Wl,-rpath,'$$ORIGIN' -Wl,--allow-shlib-undefined -o $@
