#pragma once
#include "decoder.h"

struct NmRenderer;

// A null window renders to an off-screen texture for diagnostics.
HRESULT nm_renderer_create(HWND window, UINT width, UINT height, NmRenderer** renderer);
ID3D11Device* nm_renderer_device(NmRenderer* renderer);
// S_FALSE means no frame was submitted, e.g. the window is minimized or busy.
HRESULT nm_renderer_present(NmRenderer* renderer, const NmDecodedSurface& frame);
HRESULT nm_renderer_wait_idle(NmRenderer* renderer);
void nm_renderer_destroy(NmRenderer* renderer);
