// C interface of the NM Desktop network core, implemented in Rust by
// core-net/src/ios.rs. Every entry point has exactly one wrapper in
// ios/NemoDesktop/Core/NativeCore.swift; call it through that wrapper.
//
// Text results are NUL-terminated UTF-8, `ok:...` on success and `err:...` on
// failure, and are released with nm_core_string_free. Byte results are boxed in
// nm_buffer and released (wiped) with nm_core_buffer_free.

#ifndef NM_CORE_H
#define NM_CORE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/// Checks presence of recently connected partners. `tickets` holds one endpoint
/// ticket per line; returns `ok:1|0|...` in the same order.
char *NM_CORE_RETURNS_NONNULL nm_core_probe_tickets(const char *NM_CORE_NONNULL tickets);

#if defined(__cplusplus)
#define NM_CORE_NULLABLE
#define NM_CORE_NONNULL
#define NM_CORE_RETURNS_NONNULL
#elif !__has_feature(nullability) // NOLINT
#define NM_CORE_NULLABLE
#define NM_CORE_NONNULL
#define NM_CORE_RETURNS_NONNULL
#else
#define NM_CORE_NULLABLE _Nullable
#define NM_CORE_NONNULL _Nonnull
#define NM_CORE_RETURNS_NONNULL _Nonnull
#endif

/// Checks presence of recently connected partners. `tickets` holds one endpoint
/// ticket per line; returns `ok:1|0|...` in the same order.
char *NM_CORE_RETURNS_NONNULL nm_core_probe_tickets(const char *NM_CORE_NONNULL tickets);

#if defined(__cplusplus)
extern "C" {
#endif

/// Bytes handed to the caller until `nm_core_buffer_free`.
typedef struct nm_buffer {
    /// Start of the bytes; may be NULL when `len` is 0.
    uint8_t *NM_CORE_NULLABLE ptr;
    size_t len;
    size_t capacity;
} nm_buffer;

/// Releases a string returned by this library.
void nm_core_string_free(char *NM_CORE_NULLABLE text);

/// Releases bytes returned by this library, wiping them first.
void nm_core_buffer_free(struct nm_buffer *NM_CORE_NULLABLE buffer);

/// Device ID of the node a ticket points at, without connecting to it.
/// Returns the 64-digit hex ID.
char *NM_CORE_RETURNS_NONNULL nm_core_ticket_peer(const char *NM_CORE_NONNULL ticket);

/// Argon2id credential of a long code: 16 salt bytes followed by 32 key bytes,
/// or NULL for an invalid code.
struct nm_buffer *NM_CORE_NULLABLE nm_core_derive_long(const char *NM_CORE_NONNULL code);

/// Starts the endpoint and returns its connection ticket.
///
/// `identity` points to 32 bytes. `long_code` is 48 bytes or empty
/// (`long_code_len` 0, `long_code` then ignored). `device_id` is the 10-digit
/// device number; `receive_dir` an existing absolute directory, or empty to
/// refuse incoming files.
char *NM_CORE_RETURNS_NONNULL nm_core_start(
    const uint8_t *NM_CORE_NULLABLE identity,
    size_t identity_len,
    const char *NM_CORE_NONNULL code,
    const uint8_t *NM_CORE_NULLABLE long_code,
    size_t long_code_len,
    const char *NM_CORE_NONNULL device_id,
    const char *NM_CORE_NONNULL device_name,
    const char *NM_CORE_NONNULL receive_dir);

/// Swaps the receive folder of a running endpoint; blank disables reception.
/// False when the endpoint is not running or the folder is unusable.
bool nm_core_set_receive_dir(const char *NM_CORE_NONNULL receive_dir);

/// Next host event (`viewer_connected`, `viewer_disconnected`,
/// `file_received:<size>:<name>`, `file_failed`), or NULL when none is queued.
char *NM_CORE_NULLABLE nm_core_poll_host_event(void);

/// Round trip of an authenticated PING/PONG exchange; returns `<latency> ms`.
char *NM_CORE_RETURNS_NONNULL nm_core_ping(
    const char *NM_CORE_NONNULL ticket,
    const char *NM_CORE_NONNULL code,
    bool long_code);

/// Sends one already opened file. The core takes ownership of `fd` and closes
/// it, whether the transfer succeeds or not.
char *NM_CORE_RETURNS_NONNULL nm_core_send_file_fd(
    const char *NM_CORE_NONNULL ticket,
    const char *NM_CORE_NONNULL code,
    bool long_code,
    int fd,
    const char *NM_CORE_NONNULL file_name,
    long long file_size);

/// Stops the endpoint and closes any open viewer session.
char *NM_CORE_RETURNS_NONNULL nm_core_stop(void);

/// Opens a view session; returns `width:height:allowsInput:peer:number:name`.
char *NM_CORE_RETURNS_NONNULL nm_core_open_view(
    const char *NM_CORE_NONNULL ticket,
    const char *NM_CORE_NONNULL code,
    bool long_code);

/// Re-establishes the view session after the connection dropped.
char *NM_CORE_RETURNS_NONNULL nm_core_reconnect_view(void);

/// Waits briefly for the next decodable frame: `pts_us (8, big endian) |
/// keyframe (1) | encoded bytes`. NULL without an error means "nothing yet";
/// NULL with `*error` set ends the session. `error` is released with
/// `nm_core_string_free`.
struct nm_buffer *NM_CORE_NULLABLE nm_core_next_frame(char *NM_CORE_NULLABLE *NM_CORE_NULLABLE error);

/// Closes the view session.
char *NM_CORE_RETURNS_NONNULL nm_core_close_view(void);

/// Asks the host for a fresh keyframe.
char *NM_CORE_RETURNS_NONNULL nm_core_request_keyframe(void);

/// action: 0 move, 1 left down, 2 left up, 3 right down, 4 right up,
/// 5 middle down, 6 middle up. Positions are normalized to 0...65535.
bool nm_core_mouse(int x, int y, int action);

bool nm_core_wheel(int x, int y, int delta);

/// `scan` is a PS/2 set 1 scan code (1...255).
bool nm_core_key(int scan, bool extended, bool down);

/// UTF-8 text for the remote IME, at most 4096 bytes and 1024 UTF-16 units.
bool nm_core_text(const char *NM_CORE_NONNULL text);

/// Registers the capture size before the first frame is published.
bool nm_core_begin_capture(int width, int height);

void nm_core_end_capture(void);

bool nm_core_has_viewer(void);

/// True once per keyframe the sender should produce next.
bool nm_core_take_keyframe_request(void);

/// Bit rate the encoder should target right now, in bits per second.
int nm_core_target_bitrate(void);

/// Offers one Annex B encoded frame to the connected viewer. True also when
/// nobody is watching: the frame is then accepted without being read.
/// `data` is ignored when `len` is 0.
bool nm_core_publish_video(
    const uint8_t *NM_CORE_NULLABLE data,
    size_t len,
    uint64_t pts,
    bool keyframe);

/// Allows or revokes remote input for the current and future viewers.
bool nm_core_allow_control(bool allowed);

/// Next remote input message, or NULL when the queue is empty.
struct nm_buffer *NM_CORE_NULLABLE nm_core_poll_control(void);

/// Selected path of the open session, e.g. `NMV2 P2P RTT 12 ms`.
char *NM_CORE_RETURNS_NONNULL nm_core_path_info(void);

/// Checks presence of recently connected partners. `tickets` holds one endpoint
/// ticket per line; returns `ok:1|0|...` in the same order.
char *NM_CORE_RETURNS_NONNULL nm_core_probe_tickets(const char *NM_CORE_NONNULL tickets);

#if defined(__cplusplus)
}
#endif

#endif // NM_CORE_H
