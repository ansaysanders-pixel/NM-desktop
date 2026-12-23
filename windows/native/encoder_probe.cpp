#include <windows.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mftransform.h>
#include <cstdio>
#include <cwchar>

int main() {
    HRESULT hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    if (FAILED(hr)) { std::printf("COM initialization failed: 0x%08lX\n", hr); return 1; }
    hr = MFStartup(MF_VERSION);
    if (FAILED(hr)) { std::printf("Media Foundation startup failed: 0x%08lX\n", hr); CoUninitialize(); return 1; }
    MFT_REGISTER_TYPE_INFO output = { MFMediaType_Video, MFVideoFormat_H264 };
    IMFActivate** activations = nullptr;
    UINT32 count = 0;
    hr = MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
        nullptr, &output, &activations, &count);
    if (SUCCEEDED(hr)) {
        std::printf("Hardware H.264 encoders: %u\n", count);
        for (UINT32 i = 0; i < count; ++i) {
            WCHAR* name = nullptr;
            UINT32 length = 0;
            if (SUCCEEDED(activations[i]->GetAllocatedString(MFT_FRIENDLY_NAME_Attribute, &name, &length))) {
                std::wprintf(L"  %ls\n", name);
                CoTaskMemFree(name);
            }
            activations[i]->Release();
        }
    } else std::printf("Encoder enumeration failed: 0x%08lX\n", hr);
    CoTaskMemFree(activations);
    MFShutdown();
    CoUninitialize();
    return FAILED(hr) ? 1 : 0;
}
