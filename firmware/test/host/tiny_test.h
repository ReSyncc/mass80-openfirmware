/*
 * Minimal unit-test runner: CHECK() records a failure and returns from the current test.
 *
 * Suites live next to the code they test, in firmware/components/<component>/test_host/test_*.c (found by the
 * Makefile), and register themselves:
 *
 *   static void test_something(void) { CHECK(...); }
 *   TT_SUITE(run_something_tests, 1000)
 *   {
 *       RUN(test_something);
 *   }
 *
 * Suites run in ascending order, ties by name (the built-in ones use 100..700; features use 1000 unless they
 * have a reason not to).
 */
#pragma once
#include <stdio.h>
#include <string.h>

extern int tt_failures;
extern int tt_checks;
extern const char *tt_current;

#define CHECK(cond) do { tt_checks++; if (!(cond)) { \
    fprintf(stderr, "  FAIL %s:%d [%s] %s\n", __FILE__, __LINE__, tt_current, #cond); tt_failures++; return; } } while (0)
#define CHECK_EQ_INT(a, b) do { long long _a = (long long)(a), _b = (long long)(b); tt_checks++; if (_a != _b) { \
    fprintf(stderr, "  FAIL %s:%d [%s] %s == %s (%lld != %lld)\n", __FILE__, __LINE__, tt_current, #a, #b, _a, _b); \
    tt_failures++; return; } } while (0)
#define CHECK_STR(a, b) do { const char *_a = (a), *_b = (b); tt_checks++; if (strcmp(_a, _b) != 0) { \
    fprintf(stderr, "  FAIL %s:%d [%s] \"%s\" != \"%s\"\n", __FILE__, __LINE__, tt_current, _a, _b); \
    tt_failures++; return; } } while (0)
#define CHECK_MEM(a, an, b, bn) do { tt_checks++; if ((size_t)(an) != (size_t)(bn) || memcmp((a), (b), (an)) != 0) { \
    fprintf(stderr, "  FAIL %s:%d [%s] buffers differ (%zu vs %zu bytes)\n", __FILE__, __LINE__, tt_current, \
            (size_t)(an), (size_t)(bn)); tt_failures++; return; } } while (0)

typedef void (*tt_fn)(void);
void tt_run(const char *name, tt_fn fn);
#define RUN(fn) tt_run(#fn, fn)

/* A suite: registered by a constructor before main(), run by test_main.c in (order, name) order. */
typedef struct tt_suite {
    struct tt_suite *next;
    const char *name;
    int order;
    tt_fn fn;
} tt_suite_t;
void tt_register(tt_suite_t *s);

#define TT_SUITE(fn_, order_)                                                                                      \
    static void fn_(void);                                                                                         \
    static tt_suite_t tt_suite_##fn_ = { NULL, #fn_, (order_), fn_ };                                             \
    static void tt_suite_##fn_##_ctor(void) __attribute__((constructor));                                          \
    static void tt_suite_##fn_##_ctor(void) { tt_register(&tt_suite_##fn_); }                                     \
    static void fn_(void)

/* deterministic PRNG for fuzz-style tests (xorshift32) */
static inline unsigned tt_rand(unsigned *s) { unsigned x = *s; x ^= x << 13; x ^= x >> 17; x ^= x << 5; return *s = x; }
