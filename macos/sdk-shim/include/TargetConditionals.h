/* Minimal Apple target conditionals shim for cross-compiling pure Rust/C
   crates to Mach-O from non-Apple hosts. On real macOS the SDK provides the
   authoritative header; this file is only on the cc include path for
   cross-compilation and never shipped in the final app. */
#ifndef NM_TARGET_CONDITIONALS_H
#define NM_TARGET_CONDITIONALS_H

#define TARGET_OS_MAC 1
#define TARGET_OS_OSX 1
#define TARGET_OS_IPHONE 0
#define TARGET_OS_IOS 0
#define TARGET_OS_TV 0
#define TARGET_OS_WATCH 0
#define TARGET_OS_BRIDGE 0
#define TARGET_OS_SIMULATOR 0
#define TARGET_OS_MACCATALYST 0
#define TARGET_OS_DRIVERKIT 0

#if defined(__arm64__) || defined(__aarch64__)
#define TARGET_CPU_ARM64 1
#define TARGET_CPU_ARM 0
#define TARGET_CPU_X86_64 0
#elif defined(__x86_64__)
#define TARGET_CPU_ARM64 0
#define TARGET_CPU_ARM 0
#define TARGET_CPU_X86_64 1
#endif

#define TARGET_ABI_MACHO 1
#define TARGET_RT_MAC_CFM 0
#define TARGET_RT_MAC_MACHO 1
#define TARGET_RT_64_BIT 1

#endif
