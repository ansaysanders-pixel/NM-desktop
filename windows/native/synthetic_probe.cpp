#include "encoder.h"
#include "decoder.h"
#include "renderer.h"
#include <mfapi.h>
#include <cstdio>
#include <cstring>
#include <vector>
#include <chrono>
#include <thread>

int main(int argc, char** argv) {
    const bool gpu = argc == 2 && std::strcmp(argv[1], "--gpu") == 0;
    HRESULT hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    if (FAILED(hr)) return 1;
    hr = MFStartup(MF_VERSION);
    ID3D11Device* device = nullptr;
    if (SUCCEEDED(hr)) hr = D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, D3D11_CREATE_DEVICE_BGRA_SUPPORT, nullptr, 0, D3D11_SDK_VERSION, &device, nullptr, nullptr);
    NmEncoder* encoder = nullptr; NmDecoder* decoder = nullptr;
    NmRenderer* renderer = nullptr;
    if (SUCCEEDED(hr)) hr = nm_encoder_create(device, 1920, 1080, 60, 8000000, &encoder);
    if (SUCCEEDED(hr) && gpu) {
        hr = nm_renderer_create(nullptr, 1920, 1080, &renderer);
        if (SUCCEEDED(hr)) hr = nm_decoder_create_d3d11(1920, 1080, 60, nm_renderer_device(renderer), &decoder);
    } else if (SUCCEEDED(hr)) hr = nm_decoder_create(1920, 1080, 60, &decoder);
    std::vector<BYTE> source(1920 * 1080 * 4, 100);
    D3D11_TEXTURE2D_DESC desc = {}; desc.Width = 1920; desc.Height = 1080; desc.MipLevels = 1; desc.ArraySize = 1;
    desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM; desc.SampleDesc.Count = 1; desc.Usage = D3D11_USAGE_DEFAULT;
    desc.BindFlags = D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET;
    D3D11_SUBRESOURCE_DATA init = {}; init.pSysMem = source.data(); init.SysMemPitch = 1920 * 4;
    ID3D11Texture2D* texture = nullptr;
    if (SUCCEEDED(hr)) hr = device->CreateTexture2D(&desc, &init, &texture);
    unsigned submitted = 0, encoded = 0, decoded = 0, scheduled = 0;
    FILE* dump = nullptr;
    if (argc == 2 && !gpu) fopen_s(&dump, argv[1], "wb");
    auto start = std::chrono::steady_clock::now();
    while (SUCCEEDED(hr) && std::chrono::steady_clock::now() - start < std::chrono::seconds(5)) {
        for (;;) {
            BYTE* data = nullptr; DWORD size = 0; LONGLONG pts = 0; BOOL keyframe = FALSE;
            hr = nm_encoder_poll(encoder, &data, &size, &pts, &keyframe);
            if (hr == S_FALSE) { hr = S_OK; break; }
            if (FAILED(hr)) break;
            ++encoded; if (dump) fwrite(data, 1, size, dump);
            hr = nm_decoder_submit(decoder, data, size, pts); CoTaskMemFree(data);
            if (hr == S_FALSE) hr = E_FAIL;
            if (FAILED(hr)) break;
            if (gpu) {
                NmDecodedSurface surface = {};
                while ((hr = nm_decoder_poll_surface(decoder, &surface)) == S_OK) {
                    hr = nm_renderer_present(renderer, surface);
                    surface.sample->Release();
                    surface.texture->Release();
                    if (FAILED(hr)) break;
                    ++decoded;
                }
            } else {
                BYTE* pixels = nullptr; DWORD length = 0;
                while ((hr = nm_decoder_poll(decoder, &pixels, &length)) == S_OK) { ++decoded; CoTaskMemFree(pixels); pixels = nullptr; }
            }
            if (hr == S_FALSE) hr = S_OK;
            if (FAILED(hr)) break;
        }
        if (FAILED(hr)) break;
        auto elapsed = std::chrono::steady_clock::now() - start;
        auto due = static_cast<unsigned>(std::chrono::duration_cast<std::chrono::milliseconds>(elapsed).count() * 60 / 1000);
        if (due >= scheduled) {
            scheduled = due + 1;
            hr = nm_encoder_submit(encoder, texture, std::chrono::duration_cast<std::chrono::microseconds>(elapsed).count() * 10);
            if (hr == S_FALSE) hr = S_OK; else if (SUCCEEDED(hr)) ++submitted;
        } else std::this_thread::sleep_for(std::chrono::milliseconds(1));
    }
    if (SUCCEEDED(hr) && gpu) hr = nm_renderer_wait_idle(renderer);
    std::printf("Synthetic 1080p %s: submitted %u, encoded %u, decoded %u; result 0x%08lX\n",
        gpu ? "D3D11" : "CPU", submitted, encoded, decoded, hr);
    if (dump) fclose(dump);
    if (texture) texture->Release();
    nm_decoder_destroy(decoder);
    nm_renderer_destroy(renderer);
    nm_encoder_destroy(encoder);
    if (device) device->Release();
    MFShutdown();
    CoUninitialize();
    return SUCCEEDED(hr) && decoded ? 0 : 1;
}
