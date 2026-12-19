# First-party Rudroid source. See the repository LICENSE.
OUTPUT ?= out
VULKAN_INCLUDE ?= /usr/include
LIB := $(OUTPUT)/librudroid_mali_g24_bc.so

.PHONY: all
all: $(LIB)
	install -m 644 rudroid_mali_g24_bc.json "$(OUTPUT)/"
	install -m 755 run-g24-bc.sh "$(OUTPUT)/"

$(LIB): mali_g24_icd.c
	mkdir -p "$(OUTPUT)"
	$(CC) $(CPPFLAGS) -I"$(VULKAN_INCLUDE)" $(CFLAGS) -std=c11 -O2 -Wall -Wextra -Werror \
		-fPIC -fvisibility=hidden -shared -Wl,-z,defs $(LDFLAGS) $< -o "$@" -ldl -pthread

HOSTCC ?= cc
.PHONY: check
check: $(OUTPUT)/driver-contract
	"$<"
	python3 -B tests/test_launcher.py

$(OUTPUT)/driver-contract: tests/driver_contract.c mali_g24_icd.c ../../bc_sampling.h
	mkdir -p "$(OUTPUT)"
	$(HOSTCC) $(CPPFLAGS) -I"$(VULKAN_INCLUDE)" $(HOSTCFLAGS) -std=c11 -O2 -Wall -Wextra -Werror \
		$< -o "$@" -ldl -pthread
