/* Minimal assert shim for non-Apple Mach-O cross-compilation only. */
#ifndef NM_ASSERT_H
#define NM_ASSERT_H
#ifdef NDEBUG
#define assert(x) ((void)0)
#else
#define assert(x) ((x) ? ((void)0) : __builtin_trap())
#endif
#endif
