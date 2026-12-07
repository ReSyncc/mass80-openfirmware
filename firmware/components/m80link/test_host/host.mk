# Portable protocol core and USB flow control compiled into the host tests (firmware/test/host); link_esp.c and the
# transports are ESP-IDF only. COMPONENT_DIR is this component's directory; every components/*/include is already on
# the path.
HOST_SRC += $(addprefix $(COMPONENT_DIR)/src/,cobs.c crc16.c cbor.c frame.c link.c usb_flow.c)
