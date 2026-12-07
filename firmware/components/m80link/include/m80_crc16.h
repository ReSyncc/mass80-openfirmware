/* CRC-16/CCITT-FALSE: poly 0x1021, init 0xFFFF, no reflection, xorout 0 (check value 0x29B1 for "123456789"). */
#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define M80_CRC16_INIT 0xFFFFu

uint16_t m80_crc16_update(uint16_t crc, const uint8_t *data, size_t n);
static inline uint16_t m80_crc16(const uint8_t *data, size_t n) { return m80_crc16_update(M80_CRC16_INIT, data, n); }

#ifdef __cplusplus
}
#endif
