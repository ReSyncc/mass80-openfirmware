/*
 * Device log over the M80 Link (channel 255 LINE events, docs/protocol/chan-255-log.md).
 *
 *   logfwd_start()   main.c, right after safemode_early() returned (a normal start-up: safe mode never gets here and
 *                    starts no link). Installs an esp_log vprintf hook that passes every line to the console exactly as
 *                    before and also keeps a copy in an 8 KB ring; asks safemode to repeat its two start-up lines
 *                    (decision, M-Panel) into the ring only, since they were printed before any capture could exist.
 *   the link task    (M80_TICK) while a host is linked (HELLO in this boot and transport session, a frame in the last
 *                    15 s), in the gaps of its traffic (100 ms after its last frame): sends the stored lines oldest
 *                    first, then new ones as they come, within 4 KB/s (burst 4 KB) and 16 lines per tick.
 *   GET / SET dbg.log  the level filter {"level": 0..5} (default 3 = info and above; 0 = off; not persisted) and the
 *                    counters. Emulator and test builds also take {"flood": n} (n lines from a low-priority task).
 *
 * Failure containment: the hook never blocks except on a spinlock held for one bounded copy, never allocates, never
 * logs; lines logged from an interrupt are only counted; lines the link task logs while it sends log lines are not
 * kept (no feedback loop); a line that finds no room is dropped and reported in place by a drop marker.
 */
#pragma once

#ifdef __cplusplus
extern "C" {
#endif

/** Start capturing log lines for the host link. Once; main task; normal start-up only. */
void logfwd_start(void);

#ifdef __cplusplus
}
#endif
