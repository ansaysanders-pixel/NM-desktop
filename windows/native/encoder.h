#pragma once
#include <windows.h>
#include <d3d11.h>

struct NmEncoder;
#ifdef __cplusplus
extern "C" {
#endif

// Caller initializes COM and Media Foundation and serializes all calls.
// Input texture and encoder device must belong to the same D3D11 device.
HRESULT nm_encoder_create(ID3D11Device* device, UINT width, UINT height, UINT fps, UINT bitrate, NmEncoder** encoder);
HRESULT nm_encoder_create_scaled(ID3D11Device* device, UINT source_width, UINT source_height, UINT width, UINT height,
    UINT fps, UINT bitrate, NmEncoder** encoder);
// S_FALSE means the asynchronous transform is not ready for another frame.
HRESULT nm_encoder_submit(NmEncoder* encoder, ID3D11Texture2D* bgra, LONGLONG pts_100ns);
HRESULT nm_encoder_request_keyframe(NmEncoder* encoder);
HRESULT nm_encoder_set_bitrate(NmEncoder* encoder, UINT bitrate);
// S_FALSE means no encoded frame is currently available. Free output with CoTaskMemFree.
HRESULT nm_encoder_poll(NmEncoder* encoder, BYTE** data, DWORD* size, LONGLONG* pts_100ns, BOOL* keyframe);
void nm_encoder_destroy(NmEncoder* encoder);

#ifdef __cplusplus
}
#endif
