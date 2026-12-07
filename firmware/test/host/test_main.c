/* Runs every TT_SUITE linked in (firmware/components/<component>/test_host/test_*.c), in (order, name) order. */
#include "tiny_test.h"
#include <stdlib.h>

int tt_failures = 0;
int tt_checks = 0;
const char *tt_current = "";
static int tt_tests = 0;
static tt_suite_t *tt_suites;

void tt_register(tt_suite_t *s)
{
    tt_suite_t **p = &tt_suites;
    while (*p && ((*p)->order < s->order || ((*p)->order == s->order && strcmp((*p)->name, s->name) <= 0)))
        p = &(*p)->next;
    s->next = *p;
    *p = s;
}

void tt_run(const char *name, tt_fn fn)
{
    int before = tt_failures;
    tt_current = name;
    tt_tests++;
    fn();
    printf("%-44s %s\n", name, tt_failures == before ? "ok" : "FAILED");
}

int main(void)
{
    for (const tt_suite_t *s = tt_suites; s; s = s->next) s->fn();
    printf("\n%d tests, %d checks, %d failures\n", tt_tests, tt_checks, tt_failures);
    return tt_failures ? EXIT_FAILURE : EXIT_SUCCESS;
}
