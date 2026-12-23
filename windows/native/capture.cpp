#include "capture.h"
#include <d3d11_1.h>
#include <dxgi1_2.h>
#include <wrl/client.h>
#include <new>

using Microsoft::WRL::ComPtr;

struct NmCapture {
    ComPtr<ID3D11Device> device;
    ComPtr<IDXGIOutputDuplication> duplication;
    bool held = false;
    UINT refresh_rate = 0;
    UINT width = 0, height = 0;
    RECT bounds = {};
    ComPtr<ID3D11Texture2D> motion;
    ComPtr<ID3D11RenderTargetView> motion_view;
    ComPtr<ID3D11DeviceContext1> motion_context;
    UINT motion_index = 0;
    // GDI source
    bool gdi = false;
    HDC gdi_dc = nullptr;
    HBITMAP gdi_bitmap = nullptr;
    HGDIOBJ gdi_old = nullptr;
    void* gdi_bits = nullptr;
    ComPtr<ID3D11Texture2D> gdi_texture;
};

static HRESULT open_output(UINT adapter_index, UINT output_index, ComPtr<IDXGIAdapter1>* adapter, ComPtr<IDXGIOutput>* output, DXGI_OUTPUT_DESC* desc) {
    ComPtr<IDXGIFactory1> factory;
    HRESULT hr = CreateDXGIFactory1(IID_PPV_ARGS(&factory));
    if (SUCCEEDED(hr)) hr = factory->EnumAdapters1(adapter_index, adapter->GetAddressOf());
    if (SUCCEEDED(hr)) hr = (*adapter)->EnumOutputs(output_index, output->GetAddressOf());
    if (SUCCEEDED(hr)) hr = (*output)->GetDesc(desc);
    return hr;
}

static UINT output_refresh_rate(const DXGI_OUTPUT_DESC& desc) {
    DEVMODEW mode = {};
    mode.dmSize = sizeof(mode);
    if (EnumDisplaySettingsW(desc.DeviceName, ENUM_CURRENT_SETTINGS, &mode)
        && (mode.dmFields & DM_DISPLAYFREQUENCY) && mode.dmDisplayFrequency > 1) {
        return mode.dmDisplayFrequency;
    }
    return 0;
}

static HRESULT create_device(IDXGIAdapter* adapter, ComPtr<ID3D11Device>* device) {
    const D3D_FEATURE_LEVEL levels[] = { D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0 };
    return D3D11CreateDevice(adapter, D3D_DRIVER_TYPE_UNKNOWN, nullptr,
        D3D11_CREATE_DEVICE_BGRA_SUPPORT, levels, ARRAYSIZE(levels), D3D11_SDK_VERSION,
        device->GetAddressOf(), nullptr, nullptr);
}

HRESULT nm_capture_create(UINT adapter_index, UINT output_index, NmCapture** result) {
    if (!result) return E_POINTER;
    *result = nullptr;
    ComPtr<IDXGIAdapter1> adapter;
    ComPtr<IDXGIOutput> output;
    DXGI_OUTPUT_DESC desc = {};
    HRESULT hr = open_output(adapter_index, output_index, &adapter, &output, &desc);
    if (FAILED(hr)) return hr;
    ComPtr<IDXGIOutput1> output1;
    if (SUCCEEDED(hr)) hr = output.As(&output1);

    NmCapture* capture = new (std::nothrow) NmCapture();
    if (!capture) return E_OUTOFMEMORY;
    hr = create_device(adapter.Get(), &capture->device);
    if (SUCCEEDED(hr)) hr = output1->DuplicateOutput(capture->device.Get(), &capture->duplication);
    if (FAILED(hr)) { delete capture; return hr; }
    capture->bounds = desc.DesktopCoordinates;
    capture->width = static_cast<UINT>(desc.DesktopCoordinates.right - desc.DesktopCoordinates.left);
    capture->height = static_cast<UINT>(desc.DesktopCoordinates.bottom - desc.DesktopCoordinates.top);
    capture->refresh_rate = output_refresh_rate(desc);
    if (!capture->refresh_rate) {
        DXGI_OUTDUPL_DESC duplication_desc = {};
        capture->duplication->GetDesc(&duplication_desc);
        const auto rate = duplication_desc.ModeDesc.RefreshRate;
        if (rate.Denominator) capture->refresh_rate = static_cast<UINT>((static_cast<ULONGLONG>(rate.Numerator) + rate.Denominator / 2) / rate.Denominator);
    }
    *result = capture;
    return S_OK;
}

// GDI capture reads the composited desktop into system memory and uploads it to
// a GPU texture. It is slower than desktop duplication and cannot capture every
// protected surface, but the call always returns, so a stalled duplication can be
// replaced with a pipeline that keeps the session alive.
HRESULT nm_capture_create_gdi_on(ID3D11Device* device, UINT adapter_index, UINT output_index, NmCapture** result) {
    if (!result) return E_POINTER;
    *result = nullptr;
    ComPtr<IDXGIAdapter1> adapter;
    ComPtr<IDXGIOutput> output;
    DXGI_OUTPUT_DESC desc = {};
    HRESULT hr = open_output(adapter_index, output_index, &adapter, &output, &desc);
    if (FAILED(hr)) return hr;

    NmCapture* capture = new (std::nothrow) NmCapture();
    if (!capture) return E_OUTOFMEMORY;
    if (device) { capture->device = device; }
    else { hr = create_device(adapter.Get(), &capture->device); }
    if (FAILED(hr)) { delete capture; return hr; }
    capture->gdi = true;
    capture->bounds = desc.DesktopCoordinates;
    capture->width = static_cast<UINT>(desc.DesktopCoordinates.right - desc.DesktopCoordinates.left);
    capture->height = static_cast<UINT>(desc.DesktopCoordinates.bottom - desc.DesktopCoordinates.top);
    capture->refresh_rate = output_refresh_rate(desc);

    HDC screen = GetDC(nullptr);
    if (!screen) { delete capture; return E_FAIL; }
    capture->gdi_dc = CreateCompatibleDC(screen);
    BITMAPINFO info = {};
    info.bmiHeader.biSize = sizeof(info.bmiHeader);
    info.bmiHeader.biWidth = static_cast<LONG>(capture->width);
    info.bmiHeader.biHeight = -static_cast<LONG>(capture->height);  // top-down rows
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    capture->gdi_bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &capture->gdi_bits, nullptr, 0);
    ReleaseDC(nullptr, screen);
    if (!capture->gdi_dc || !capture->gdi_bitmap || !capture->gdi_bits) { nm_capture_destroy(capture); return E_FAIL; }
    capture->gdi_old = SelectObject(capture->gdi_dc, capture->gdi_bitmap);
    *result = capture;
    return S_OK;
}

HRESULT nm_capture_create_gdi(UINT adapter_index, UINT output_index, NmCapture** result) {
    return nm_capture_create_gdi_on(nullptr, adapter_index, output_index, result);
}

HRESULT nm_capture_create_motion(UINT fps, NmCapture** result) {
    if (!result) return E_POINTER;
    *result = nullptr;
    if (fps < 30 || fps > 120) return E_INVALIDARG;
    auto* capture = new (std::nothrow) NmCapture();
    if (!capture) return E_OUTOFMEMORY;
    capture->refresh_rate = fps;
    ComPtr<ID3D11DeviceContext> context;
    HRESULT hr = D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        nullptr, 0, D3D11_SDK_VERSION, &capture->device, nullptr, &context);
    if (SUCCEEDED(hr)) hr = context.As(&capture->motion_context);
    D3D11_TEXTURE2D_DESC desc = {};
    desc.Width = 1920; desc.Height = 1080;
    desc.MipLevels = 1; desc.ArraySize = 1;
    desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.BindFlags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
    if (SUCCEEDED(hr)) hr = capture->device->CreateTexture2D(&desc, nullptr, &capture->motion);
    if (SUCCEEDED(hr)) hr = capture->device->CreateRenderTargetView(capture->motion.Get(), nullptr, &capture->motion_view);
    if (FAILED(hr)) { delete capture; return hr; }
    *result = capture;
    return S_OK;
}

static void draw_motion(NmCapture* capture) {
    const UINT frame = capture->motion_index++;
    const FLOAT dark[] = {0.08f, 0.10f, 0.17f, 1.f};
    capture->motion_context->ClearRenderTargetView(capture->motion_view.Get(), dark);
    const FLOAT colors[][4] = {{0.79f, 0.3f, 0.11f, 1.f}, {0.09f, 0.67f, 0.39f, 1.f}, {0.19f, 0.47f, 0.8f, 1.f}};
    // Several blocks move independently through the full 1080p viewport.
    for (UINT i = 0; i < ARRAYSIZE(colors); ++i) {
        const LONG left = static_cast<LONG>((frame * (13 + 7 * i) + 733 * i) % 1632);
        const LONG top = static_cast<LONG>((frame * (7 + 3 * i) + 241 * i) % 864);
        const D3D11_RECT area = {left, top, left + 288, top + 216};
        capture->motion_context->ClearView(capture->motion_view.Get(), colors[i], &area, 1);
    }
}

HRESULT nm_capture_next(NmCapture* capture, UINT timeout_ms, ID3D11Texture2D** texture) {
    if (!capture || !texture) return E_POINTER;
    *texture = nullptr;
    if (capture->gdi) {
        HDC screen = GetDC(nullptr);
        if (!screen) return E_FAIL;
        HGDIOBJ previous = SelectObject(capture->gdi_dc, capture->gdi_bitmap);
        const BOOL copied = BitBlt(capture->gdi_dc, 0, 0, static_cast<int>(capture->width), static_cast<int>(capture->height),
            screen, capture->bounds.left, capture->bounds.top, SRCCOPY);
        SelectObject(capture->gdi_dc, previous);
        ReleaseDC(nullptr, screen);
        if (!copied) return E_FAIL;
        if (!capture->gdi_texture) {
            D3D11_TEXTURE2D_DESC desc = {};
            desc.Width = capture->width; desc.Height = capture->height; desc.MipLevels = 1; desc.ArraySize = 1;
            desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM; desc.SampleDesc.Count = 1; desc.Usage = D3D11_USAGE_DEFAULT;
            desc.BindFlags = D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET;
            const HRESULT created = capture->device->CreateTexture2D(&desc, nullptr, &capture->gdi_texture);
            if (FAILED(created)) return created;
        }
        ComPtr<ID3D11DeviceContext> context;
        capture->device->GetImmediateContext(&context);
        context->UpdateSubresource(capture->gdi_texture.Get(), 0, nullptr, capture->gdi_bits, capture->width * 4, 0);
        *texture = capture->gdi_texture.Get();
        (*texture)->AddRef();
        return S_OK;
    }
    if (capture->held) {
        HRESULT hr = nm_capture_release_frame(capture);
        if (FAILED(hr)) return hr;
    }
    if (capture->motion) {
        draw_motion(capture);
        *texture = capture->motion.Get();
        (*texture)->AddRef();
        capture->held = true;
        return S_OK;
    }
    DXGI_OUTDUPL_FRAME_INFO info = {};
    ComPtr<IDXGIResource> resource;
    HRESULT hr = capture->duplication->AcquireNextFrame(timeout_ms, &info, &resource);
    if (FAILED(hr)) return hr;
    capture->held = true;
    ComPtr<ID3D11Texture2D> frame;
    hr = resource.As(&frame);
    if (FAILED(hr)) { capture->duplication->ReleaseFrame(); capture->held = false; return hr; }
    *texture = frame.Detach();
    return S_OK;
}

HRESULT nm_capture_release_frame(NmCapture* capture) {
    if (!capture) return E_POINTER;
    if (capture->gdi) return S_OK;
    if (!capture->held) return DXGI_ERROR_INVALID_CALL;
    HRESULT hr = capture->duplication ? capture->duplication->ReleaseFrame() : S_OK;
    capture->held = false;
    return hr;
}

HRESULT nm_capture_device(NmCapture* capture, ID3D11Device** device) {
    if (!capture || !device) return E_POINTER;
    *device = capture->device.Get();
    (*device)->AddRef();
    return S_OK;
}

HRESULT nm_capture_dimensions(NmCapture* capture, UINT* width, UINT* height) {
    if (!capture || !width || !height) return E_POINTER;
    if (capture->motion) { *width = 1920; *height = 1080; return S_OK; }
    if (capture->gdi) { *width = capture->width; *height = capture->height; return S_OK; }
    DXGI_OUTDUPL_DESC desc = {};
    capture->duplication->GetDesc(&desc);
    *width = desc.ModeDesc.Width;
    *height = desc.ModeDesc.Height;
    return S_OK;
}

UINT nm_capture_refresh_rate(NmCapture* capture) { return capture ? capture->refresh_rate : 0; }

HRESULT nm_texture_copy(ID3D11Device* device, ID3D11Texture2D* source, ID3D11Texture2D** cache) {
    if (!device || !source || !cache) return E_POINTER;
    D3D11_TEXTURE2D_DESC desc = {};
    source->GetDesc(&desc);
    if (*cache) {
        D3D11_TEXTURE2D_DESC existing = {}; (*cache)->GetDesc(&existing);
        if (existing.Width != desc.Width || existing.Height != desc.Height || existing.Format != desc.Format) {
            (*cache)->Release(); *cache = nullptr;
        }
    }
    if (!*cache) {
        desc.BindFlags = D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET;
        desc.MiscFlags = 0; desc.CPUAccessFlags = 0; desc.Usage = D3D11_USAGE_DEFAULT;
        HRESULT hr = device->CreateTexture2D(&desc, nullptr, cache);
        if (FAILED(hr)) return hr;
    }
    ComPtr<ID3D11DeviceContext> context;
    device->GetImmediateContext(&context);
    context->CopyResource(*cache, source);
    return S_OK;
}

void nm_texture_release(ID3D11Texture2D* texture) { if (texture) texture->Release(); }
void nm_device_release(ID3D11Device* device) { if (device) device->Release(); }

void nm_capture_destroy(NmCapture* capture) {
    if (!capture) return;
    if (capture->held) nm_capture_release_frame(capture);
    if (capture->gdi) {
        if (capture->gdi_dc) {
            if (capture->gdi_old) SelectObject(capture->gdi_dc, capture->gdi_old);
            DeleteDC(capture->gdi_dc);
        }
        if (capture->gdi_bitmap) DeleteObject(capture->gdi_bitmap);
    }
    delete capture;
}
