#pragma once
#include <windows.h>
#include <d3d11.h>
#include <mfobjects.h>
struct NmDecoder;
struct NmDecodedSurface {
    ID3D11Texture2D* texture;
    IMFSample* sample;
    UINT subresource;
    RECT source;
    BOOL bt709;
    BOOL full_range;
};
#ifdef __cplusplus
extern "C" {
#endif
// COM and Media Foundation must be initialized on this thread.
HRESULT nm_decoder_create(UINT width, UINT height, UINT fps, NmDecoder** decoder);
HRESULT nm_decoder_create_d3d11(UINT width, UINT height, UINT fps, ID3D11Device* device, NmDecoder** decoder);
// S_FALSE indicates that output must be drained before retrying the same frame.
HRESULT nm_decoder_submit(NmDecoder* decoder, const BYTE* bytes, DWORD length, LONGLONG pts_100ns);
// S_FALSE indicates that more input is required. Output is top-down BGRA.
// Free the returned buffer with CoTaskMemFree.
HRESULT nm_decoder_poll(NmDecoder* decoder, BYTE** pixels, DWORD* length);
// On S_OK the caller owns both references and must keep the sample alive while using the surface.
HRESULT nm_decoder_poll_surface(NmDecoder* decoder, NmDecodedSurface* surface);
HRESULT nm_decoder_flush(NmDecoder* decoder);
void nm_decoder_destroy(NmDecoder* decoder);
#ifdef __cplusplus
}
#endif
