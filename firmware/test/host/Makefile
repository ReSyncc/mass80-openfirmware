# Host unit tests for the hardware-independent firmware code (protocol codec, dispatcher, registry, stats parsing
# and formatting, ...). Built with the host compiler under AddressSanitizer + UndefinedBehaviorSanitizer.
#
#   make -C firmware/test/host test        build + run
#   make -C firmware/test/host clean
#
# SANITIZE= (empty) builds without sanitizers, e.g. for compilers that lack them.
#
# Tests live with the code they test. For every firmware/components/<c>/test_host/ directory:
#   test_*.c   test sources (each registers its suites with TT_SUITE, tiny_test.h); all are compiled in
#   host.mk    optional; adds the component's portable sources to HOST_SRC (and extra include dirs to HOST_INC).
#              COMPONENT_DIR is set to the component's directory while it is read. Every components/*/include
#              directory is on the include path already.
# Nothing here changes when a component (feature) is added.

ROOT      := $(abspath ../..)
REPO      := $(abspath ../../..)
BUILD     := build
CC        ?= cc
PYTHON    ?= python3
SANITIZE  ?= -fsanitize=address,undefined -fno-sanitize-recover=undefined -fno-omit-frame-pointer
CFLAGS    ?= -std=c99 -O1 -g -Wall -Wextra -Werror -Wshadow -Wpointer-arith -Wno-missing-field-initializers
CFLAGS    += $(SANITIZE)
LDFLAGS   += $(SANITIZE)

COMPONENTS := $(ROOT)/components
HOST_SRC  :=
HOST_INC  :=
HOST_MKS  := $(sort $(wildcard $(COMPONENTS)/*/test_host/host.mk))
$(foreach mk,$(HOST_MKS),$(eval COMPONENT_DIR := $(abspath $(dir $(mk))..))$(eval include $(mk)))

INCLUDES  := $(addprefix -I,$(sort $(wildcard $(COMPONENTS)/*/include)) $(HOST_INC) $(abspath $(BUILD)) $(CURDIR))
SRC_FW    := $(HOST_SRC)
SRC_TEST  := test_main.c $(sort $(wildcard $(COMPONENTS)/*/test_host/test_*.c))
# every golden vector file, discovered (tools/m80link.py generates them)
VECTORS   := $(sort $(wildcard $(REPO)/docs/protocol/vectors/*.json)) \
             $(sort $(wildcard $(REPO)/docs/contracts/*/fixtures/vectors.json))
HEADERS   := $(wildcard $(COMPONENTS)/*/include/*.h $(COMPONENTS)/*/*.h $(COMPONENTS)/*/test_host/*.h)

.PHONY: test all clean
all: $(BUILD)/host_tests

test: $(BUILD)/host_tests
	ASAN_OPTIONS=detect_leaks=0:abort_on_error=1 UBSAN_OPTIONS=print_stacktrace=1:halt_on_error=1 ./$(BUILD)/host_tests

$(BUILD)/vectors.h: $(VECTORS) gen_vectors.py | $(BUILD)
	$(PYTHON) gen_vectors.py $@ $(VECTORS)

$(BUILD)/host_tests: $(SRC_FW) $(SRC_TEST) tiny_test.h $(BUILD)/vectors.h $(HEADERS) $(HOST_MKS) Makefile | $(BUILD)
	$(CC) $(CFLAGS) $(INCLUDES) $(SRC_FW) $(SRC_TEST) -o $@ $(LDFLAGS) -lm

$(BUILD):
	mkdir -p $@

clean:
	rm -rf $(BUILD)
