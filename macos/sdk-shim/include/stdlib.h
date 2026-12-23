/* Minimal stdlib.h shim for non-Apple Mach-O cross-compilation only. */
#ifndef NM_STDLIB_H
#define NM_STDLIB_H
#include <stddef.h>
#define abort() __builtin_trap()
void *malloc(size_t size);
void free(void *ptr);
#endif
