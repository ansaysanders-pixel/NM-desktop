#pragma once
#include <windows.h>
struct NmViewer;
struct NmViewerEvent { UINT kind, a, b, c; };
struct NmViewerStats { ULONGLONG decoded, presented; BOOL d3d11; };
#ifdef __cplusplus
extern "C" {
#endif
// COM and Media Foundation must be initialized on the calling thread.
HRESULT nm_viewer_create(UINT width, UINT height, BOOL allow_input, NmViewer** viewer);
// Returns S_FALSE if a fresh keyframe is needed after changing decode mode.
HRESULT nm_viewer_submit(NmViewer* viewer, const BYTE* bytes, DWORD length, LONGLONG pts_100ns, BOOL keyframe);
HRESULT nm_viewer_resync(NmViewer* viewer);
// Processes native window messages. Returns S_FALSE once the user closes it.
HRESULT nm_viewer_pump(NmViewer* viewer);
// Returns S_FALSE when there is no pending input event.
HRESULT nm_viewer_next_event(NmViewer* viewer, NmViewerEvent* event);
HRESULT nm_viewer_set_path(NmViewer* viewer, const char* text);
HRESULT nm_viewer_stats(NmViewer* viewer, NmViewerStats* stats);
void nm_viewer_destroy(NmViewer* viewer);
#ifdef __cplusplus
}
#endif
