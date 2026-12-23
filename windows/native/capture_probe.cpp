#include "capture.h"
#include <cstdio>

int main() {
    NmCapture* capture = nullptr;
    HRESULT hr = nm_capture_create(0, 0, &capture);
    if (FAILED(hr)) { std::printf("DXGI capture initialization failed: 0x%08lX\n", hr); return 1; }
    UINT frames = 0;
    const ULONGLONG start = GetTickCount64();
    while (GetTickCount64() - start < 3000) {
        ID3D11Texture2D* texture = nullptr;
        hr = nm_capture_next(capture, 100, &texture);
        if (hr == DXGI_ERROR_WAIT_TIMEOUT) continue;
        if (FAILED(hr)) { std::printf("DXGI acquire failed: 0x%08lX\n", hr); nm_capture_destroy(capture); return 1; }
        D3D11_TEXTURE2D_DESC description = {};
        texture->GetDesc(&description);
        if (frames++ == 0) std::printf("Desktop texture: %u x %u, format %u\n", description.Width, description.Height, description.Format);
        texture->Release();
        hr = nm_capture_release_frame(capture);
        if (FAILED(hr)) { std::printf("DXGI release failed: 0x%08lX\n", hr); nm_capture_destroy(capture); return 1; }
    }
    std::printf("Frames received in 3 seconds: %u (desktop changes only)\n", frames);
    nm_capture_destroy(capture);
    return 0;
}
