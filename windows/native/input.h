#pragma once
#include <windows.h>
#ifdef __cplusplus
extern "C" {
#endif

// These functions do not authenticate callers. The session layer must verify
// access and current local consent before dispatching any remote event.
enum NmMouseAction { NM_MOVE, NM_LEFT_DOWN, NM_LEFT_UP, NM_RIGHT_DOWN, NM_RIGHT_UP, NM_MIDDLE_DOWN, NM_MIDDLE_UP };
struct NmInput;
HRESULT nm_input_create(UINT adapter_index, UINT output_index, NmInput** input);
HRESULT nm_input_mouse(NmInput* input, UINT16 x, UINT16 y, NmMouseAction action);
HRESULT nm_input_wheel(NmInput* input, UINT16 x, UINT16 y, INT16 delta);
void nm_input_destroy(NmInput* input);
HRESULT nm_mouse(UINT16 x, UINT16 y, NmMouseAction action);
HRESULT nm_scancode(UINT16 scan, BOOL extended, BOOL down);
HRESULT nm_text(const WCHAR* text, UINT length);

#ifdef __cplusplus
}
#endif
