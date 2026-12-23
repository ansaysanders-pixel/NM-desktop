#include "decoder.h"
#include <mfapi.h>
#include <cstdio>
#include <fstream>
#include <iterator>
#include <vector>

int wmain(int argc, wchar_t** argv) {
    if (argc != 2) return 2;
    std::ifstream input(argv[1], std::ios::binary);
    if (!input) return 2;
    HRESULT hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    if (FAILED(hr)) return 1;
    hr = MFStartup(MF_VERSION);
    NmDecoder* decoder = nullptr;
    if (SUCCEEDED(hr)) hr = nm_decoder_create(1080, 1080, 30, &decoder);
    unsigned decoded = 0, submitted = 0;
    while (SUCCEEDED(hr)) {
        DWORD size = 0; input.read(reinterpret_cast<char*>(&size), sizeof(size));
        if (!input) break;
        if (!size || size > 1024 * 1024) { hr = E_INVALIDARG; break; }
        std::vector<BYTE> bytes(size); input.read(reinterpret_cast<char*>(bytes.data()), size);
        if (!input) { hr = E_FAIL; break; }
        hr = nm_decoder_submit(decoder, bytes.data(), size, static_cast<LONGLONG>(submitted) * 333333);
        if (hr == S_FALSE) { hr = E_FAIL; break; }
        if (FAILED(hr)) break;
        ++submitted;
        BYTE* pixels = nullptr; DWORD length = 0;
        while ((hr = nm_decoder_poll(decoder, &pixels, &length)) == S_OK) { ++decoded; CoTaskMemFree(pixels); pixels = nullptr; }
        if (hr == S_FALSE) hr = S_OK;
    }
    std::printf("Submitted %u, decoded %u 1080x1080 frames; result 0x%08lX\n", submitted, decoded, hr);
    nm_decoder_destroy(decoder); MFShutdown(); CoUninitialize();
    return SUCCEEDED(hr) && decoded ? 0 : 1;
}
