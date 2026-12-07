# Portable protocol core (src/cobs.c crc16.c cbor.c frame.c link.c) and the USB flow control (src/usb_flow.c) are also
# compiled by firmware/test/host (test_host/host.mk). Plain idf_component_register(): nothing here self-registers
# (m80_reg.h). board: USB PHY routing (board_usb.h) for the USB CDC transport.
idf_component_register(
    SRCS src/cobs.c src/crc16.c src/cbor.c src/frame.c src/link.c src/usb_flow.c
         src/link_esp.c src/transport_uart.c src/transport_usb_cdc.c
    INCLUDE_DIRS include
    REQUIRES esp_driver_uart
    PRIV_REQUIRES esp_timer esp_hw_support freertos log board espressif__esp_tinyusb espressif__tinyusb
)
