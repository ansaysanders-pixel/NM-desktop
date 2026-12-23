#include "capture.h"
#include "encoder.h"
#include "decoder.h"
#include <dxgi.h>
#include <mfapi.h>
#include <cstdio>
#include <chrono>
#include <thread>

int main() {
    HRESULT hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    if (FAILED(hr)) return 1;
    hr = MFStartup(MF_VERSION);
    if (FAILED(hr)) { CoUninitialize(); return 1; }
    NmCapture* capture = nullptr;
    NmEncoder* encoder = nullptr;
    NmDecoder* decoder = nullptr;
    ID3D11Device* device = nullptr;
    hr = nm_capture_create(0, 0, &capture);
    if (SUCCEEDED(hr)) hr = nm_capture_device(capture, &device);
    if (SUCCEEDED(hr)) hr = nm_encoder_create(device, 1920, 1080, 60, 8000000, &encoder);
    if (SUCCEEDED(hr)) hr = nm_decoder_create(1920, 1080, 60, &decoder);
    if (FAILED(hr)) {
        std::printf("Initialization failed: 0x%08lX\n", hr);
        nm_encoder_destroy(encoder); nm_decoder_destroy(decoder); if (device) device->Release(); nm_capture_destroy(capture); MFShutdown(); CoUninitialize(); return 1;
    }
    ID3D11Texture2D* desktop = nullptr;
    hr = nm_capture_next(capture, 3000, &desktop);
    ID3D11Texture2D* repeated = nullptr;
    if (SUCCEEDED(hr)) {
        D3D11_TEXTURE2D_DESC desc = {}; desktop->GetDesc(&desc);
        desc.BindFlags = D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET;
        desc.MiscFlags = 0; desc.CPUAccessFlags = 0; desc.Usage = D3D11_USAGE_DEFAULT;
        hr = device->CreateTexture2D(&desc, nullptr, &repeated);
        if (SUCCEEDED(hr)) {
            ID3D11DeviceContext* context = nullptr; device->GetImmediateContext(&context);
            context->CopyResource(repeated, desktop); context->Flush(); context->Release();
        }
        desktop->Release();
        HRESULT release = nm_capture_release_frame(capture);
        if (SUCCEEDED(hr)) hr = release;
    }
    unsigned submitted = 0, encoded = 0, decoded = 0, scheduled = 0, keyframes = 0, annexb = 0, sps = 0, pps = 0;
    auto start = std::chrono::steady_clock::now();
    while (std::chrono::steady_clock::now() - start < std::chrono::seconds(5) && SUCCEEDED(hr)) {
        for (;;) {
            BYTE* data = nullptr; DWORD size = 0; LONGLONG pts = 0; BOOL keyframe = FALSE;
            hr = nm_encoder_poll(encoder, &data, &size, &pts, &keyframe);
            if (hr == S_FALSE) { hr = S_OK; break; }
            if (FAILED(hr)) break;
            ++encoded; if (keyframe) ++keyframes;
            if (size >= 4 && data[0] == 0 && data[1] == 0 && (data[2] == 1 || (data[2] == 0 && data[3] == 1))) ++annexb;
            for (DWORD i = 0; i + 4 < size; ++i) {
                if (data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1) {
                    BYTE type = data[i + 3] & 0x1f;
                    if (type == 7) ++sps;
                    if (type == 8) ++pps;
                }
            }
            HRESULT decode_result = nm_decoder_submit(decoder, data, size, pts);
            if (decode_result == S_FALSE) {
                BYTE* pixels = nullptr; DWORD length = 0;
                while (nm_decoder_poll(decoder, &pixels, &length) == S_OK) { ++decoded; CoTaskMemFree(pixels); pixels = nullptr; }
                decode_result = nm_decoder_submit(decoder, data, size, pts);
            }
            CoTaskMemFree(data);
            if (FAILED(decode_result) || decode_result == S_FALSE) { hr = FAILED(decode_result) ? decode_result : E_FAIL; break; }
            BYTE* pixels = nullptr; DWORD length = 0;
            while ((decode_result = nm_decoder_poll(decoder, &pixels, &length)) == S_OK) { ++decoded; CoTaskMemFree(pixels); pixels = nullptr; }
            if (FAILED(decode_result)) { hr = decode_result; break; }
        }
        if (FAILED(hr)) break;
        auto elapsed = std::chrono::steady_clock::now() - start;
        auto due = static_cast<unsigned>(std::chrono::duration_cast<std::chrono::milliseconds>(elapsed).count() * 60 / 1000);
        if (due >= scheduled) {
            scheduled = due + 1;
            auto pts = std::chrono::duration_cast<std::chrono::microseconds>(elapsed).count() * 10;
            hr = nm_encoder_submit(encoder, repeated, pts);
            if (hr == S_FALSE) hr = S_OK; else if (SUCCEEDED(hr)) ++submitted;
        } else std::this_thread::sleep_for(std::chrono::milliseconds(1));
    }
    std::printf("Repeated 1080p texture: submitted %u, encoded %u, decoded %u in 5 seconds; keyframes %u, Annex-B %u, SPS %u, PPS %u\n", submitted, encoded, decoded, keyframes, annexb, sps, pps);
    if (FAILED(hr)) std::printf("Encoder failure: 0x%08lX\n", hr);
    if (repeated) repeated->Release();
    nm_decoder_destroy(decoder); nm_encoder_destroy(encoder); device->Release(); nm_capture_destroy(capture); MFShutdown(); CoUninitialize();
    return FAILED(hr) ? 1 : 0;
}
