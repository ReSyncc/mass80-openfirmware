/* ESP-IDF backends of the files core (files_fatfs.c): the SD card through FatFs, SHA-256 through mbedTLS. */
#pragma once
#include "files_core.h"

/** Find the SD card's FatFs drive (worker task, before the first request; SD I/O). */
void files_fatfs_init(void);
const files_fs_t *files_fatfs(void);
const files_hash_t *files_sha256(void);
