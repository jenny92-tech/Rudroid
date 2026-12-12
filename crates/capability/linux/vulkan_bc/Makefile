# First-party Rudroid source. See the repository LICENSE.
OUTPUT ?= out
VULKAN_INCLUDE ?= /usr/include
VULKAN_LIBS ?= -l:libvulkan.so.1
HOSTCC ?= cc
WARN = -std=c11 -O2 -Wall -Wextra -Werror

# The runtime uses the header directly. The default builds just the inspector.
.PHONY: all portable check-portable g24 check-g24 check
all: portable
portable: $(OUTPUT)/bc-caps
$(OUTPUT)/bc-caps: bc_caps.c bc_sampling.h
	mkdir -p "$(OUTPUT)"
	$(CC) $(CPPFLAGS) -I"$(VULKAN_INCLUDE)" $(CFLAGS) $(WARN) $< $(LDFLAGS) $(VULKAN_LIBS) -o "$@"

check-portable: $(OUTPUT)/caps-host
	"$<"

$(OUTPUT)/caps-host: tests/caps_host.c bc_caps.c bc_sampling.h
	mkdir -p "$(OUTPUT)"
	$(HOSTCC) $(CPPFLAGS) -I"$(VULKAN_INCLUDE)" $(HOSTCFLAGS) $(WARN) $< -o "$@"

g24 check-g24:
	$(MAKE) -C shims/mali_g24 OUTPUT="$(abspath $(OUTPUT))" VULKAN_INCLUDE="$(abspath $(VULKAN_INCLUDE))" $(if $(filter g24,$@),all,check)

check: check-portable
ifneq ($(wildcard shims/mali_g24),)
check: check-g24
endif
