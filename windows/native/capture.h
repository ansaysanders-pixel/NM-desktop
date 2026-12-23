#pragma once
#include <windows.h>
#include <d3d11.h>

// Calls on one capture object must be serialized by the caller.
struct NmCapture;

#ifdef __cplusplus
extern "C" {
#endif

// Enumerates the requested output of the requested adapter, starting from zero.
HRESULT nm_capture_create(UINT adapter_index, UINT output_index, NmCapture** capture);
// GDI desktop capture. Slower than DXGI duplication, but it never blocks the
// capture thread, so it is used after a duplication acquire stalls.
HRESULT nm_capture_create_gdi(UINT adapter_index, UINT output_index, NmCapture** capture);
// GDI capture that shares an existing device, so its frames can be copied into
// a texture the encoder already uses.
HRESULT nm_capture_create_gdi_on(ID3D11Device* device, UINT adapter_index, UINT output_index, NmCapture** capture);
// Diagnostic source. Generates moving pixels without reading the desktop.
HRESULT nm_capture_create_motion(UINT fps, NmCapture** capture);

// Returned texture has an owned COM reference. Caller releases it before calling
// nm_capture_release_frame or the next call to nm_capture_next. A timeout
// or ACCESS_LOST is returned as DXGI HRESULT.
HRESULT nm_capture_next(NmCapture* capture, UINT timeout_ms, ID3D11Texture2D** texture);
HRESULT nm_capture_release_frame(NmCapture* capture);

// Returned device has an owned COM reference and can be used by a D3D11-aware encoder.
HRESULT nm_capture_device(NmCapture* capture, ID3D11Device** device);
HRESULT nm_capture_dimensions(NmCapture* capture, UINT* width, UINT* height);
UINT nm_capture_refresh_rate(NmCapture* capture);
// Create or update a private GPU copy, allowing an IDR even on a static desktop.
HRESULT nm_texture_copy(ID3D11Device* device, ID3D11Texture2D* source, ID3D11Texture2D** cache);
void nm_texture_release(ID3D11Texture2D* texture);
void nm_device_release(ID3D11Device* device);
void nm_capture_destroy(NmCapture* capture);

#ifdef __cplusplus
}
#endif
