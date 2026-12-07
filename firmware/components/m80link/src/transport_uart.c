/* UART backend. In the emulator, UART1 is bridged to the test harness / a TCP port (emu/periph/uart.py). */
#include "m80_transport.h"
#include "sdkconfig.h"
#include "driver/uart.h"
#include "esp_log.h"
#include "freertos/FreeRTOS.h"

#define PORT ((uart_port_t)CONFIG_M80_LINK_UART_PORT)

static int uart_open(const m80_transport_t *t)
{
    (void)t;
    const uart_config_t cfg = {
        .baud_rate = CONFIG_M80_LINK_UART_BAUD,
        .data_bits = UART_DATA_8_BITS,
        .parity = UART_PARITY_DISABLE,
        .stop_bits = UART_STOP_BITS_1,
        .flow_ctrl = UART_HW_FLOWCTRL_DISABLE,
        .source_clk = UART_SCLK_DEFAULT,
    };
    /* 8 KB RX ring: room for two maximum-size frames; TX is written straight to the FIFO (blocking). */
    if (uart_driver_install(PORT, 8192, 0, 0, NULL, 0) != ESP_OK) return -1;
    if (uart_param_config(PORT, &cfg) != ESP_OK) return -1;
    if (uart_set_pin(PORT, CONFIG_M80_LINK_UART_TX_GPIO, CONFIG_M80_LINK_UART_RX_GPIO,
                     UART_PIN_NO_CHANGE, UART_PIN_NO_CHANGE) != ESP_OK) return -1;
    return 0;
}

static int uart_read(const m80_transport_t *t, uint8_t *buf, size_t cap, uint32_t timeout_ms)
{
    (void)t;
    /* block for the first byte only, then take whatever else is already buffered */
    int n = uart_read_bytes(PORT, buf, 1, pdMS_TO_TICKS(timeout_ms));
    if (n <= 0) return n;
    size_t avail = 0;
    uart_get_buffered_data_len(PORT, &avail);
    if (avail > cap - 1) avail = cap - 1;
    if (avail) {
        int m = uart_read_bytes(PORT, buf + 1, (uint32_t)avail, 0);
        if (m > 0) n += m;
    }
    return n;
}

static int uart_write(const m80_transport_t *t, const uint8_t *buf, size_t n)
{
    (void)t;
    return uart_write_bytes(PORT, buf, n);
}

static const m80_transport_t s_uart = {
    .name = "uart" ,
    .open = uart_open,
    .read = uart_read,
    .write = uart_write,
};

const m80_transport_t *m80_transport_uart(void) { return &s_uart; }
