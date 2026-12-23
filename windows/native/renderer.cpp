#define NOMINMAX
#include "renderer.h"
#include <algorithm>
#include <d3d11_4.h>
#include <dxgi1_3.h>
#include <mferror.h>
#include <wrl/client.h>
#include <new>

using Microsoft::WRL::ComPtr;

struct NmRenderer {
    HWND window = nullptr;
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    ComPtr<ID3D11VideoDevice> video_device;
    ComPtr<ID3D11VideoContext> video_context;
    ComPtr<IDXGISwapChain1> chain;
    ComPtr<ID3D11Texture2D> target;
    ComPtr<ID3D11VideoProcessorEnumerator> enumerator;
    ComPtr<ID3D11VideoProcessor> processor;
    ComPtr<ID3D11VideoProcessorOutputView> output;
    UINT target_width = 0, target_height = 0, source_width = 0, source_height = 0;
};

HRESULT nm_renderer_create(HWND window, UINT width, UINT height, NmRenderer** result) {
    if (!result) return E_POINTER;
    *result = nullptr;
    if (!width || !height) return E_INVALIDARG;
    auto* renderer = new (std::nothrow) NmRenderer();
    if (!renderer) return E_OUTOFMEMORY;
    renderer->window = window;
    renderer->target_width = width;
    renderer->target_height = height;
    HRESULT hr = D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr,
        D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        nullptr, 0, D3D11_SDK_VERSION, &renderer->device, nullptr, &renderer->context);
    ComPtr<ID3D11Multithread> multithread;
    if (SUCCEEDED(hr)) hr = renderer->context.As(&multithread);
    if (SUCCEEDED(hr)) multithread->SetMultithreadProtected(TRUE);
    if (SUCCEEDED(hr)) hr = renderer->device.As(&renderer->video_device);
    if (SUCCEEDED(hr)) hr = renderer->context.As(&renderer->video_context);

    if (SUCCEEDED(hr) && window) {
        ComPtr<IDXGIDevice1> dxgi_device;
        ComPtr<IDXGIAdapter> adapter;
        ComPtr<IDXGIFactory2> factory;
        hr = renderer->device.As(&dxgi_device);
        if (SUCCEEDED(hr)) hr = dxgi_device->GetAdapter(&adapter);
        if (SUCCEEDED(hr)) hr = adapter->GetParent(IID_PPV_ARGS(&factory));
        DXGI_SWAP_CHAIN_DESC1 desc = {};
        desc.Width = width;
        desc.Height = height;
        desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
        desc.SampleDesc.Count = 1;
        desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
        desc.BufferCount = 2;
        desc.Scaling = DXGI_SCALING_STRETCH;
        desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL;
        desc.AlphaMode = DXGI_ALPHA_MODE_IGNORE;
        if (SUCCEEDED(hr)) hr = factory->CreateSwapChainForHwnd(renderer->device.Get(), window, &desc,
            nullptr, nullptr, &renderer->chain);
        if (SUCCEEDED(hr)) {
            dxgi_device->SetMaximumFrameLatency(1);
            factory->MakeWindowAssociation(window, DXGI_MWA_NO_ALT_ENTER);
        }
    } else if (SUCCEEDED(hr)) {
        D3D11_TEXTURE2D_DESC desc = {};
        desc.Width = width;
        desc.Height = height;
        desc.MipLevels = 1;
        desc.ArraySize = 1;
        desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
        desc.SampleDesc.Count = 1;
        desc.BindFlags = D3D11_BIND_RENDER_TARGET;
        hr = renderer->device->CreateTexture2D(&desc, nullptr, &renderer->target);
    }
    if (FAILED(hr)) { delete renderer; return hr; }
    *result = renderer;
    return S_OK;
}

ID3D11Device* nm_renderer_device(NmRenderer* renderer) { return renderer ? renderer->device.Get() : nullptr; }

static HRESULT configure(NmRenderer* renderer, const D3D11_TEXTURE2D_DESC& source) {
    renderer->output.Reset();
    renderer->processor.Reset();
    renderer->enumerator.Reset();
    D3D11_VIDEO_PROCESSOR_CONTENT_DESC desc = {};
    desc.InputFrameFormat = D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE;
    desc.InputFrameRate = {60, 1};
    desc.OutputFrameRate = {60, 1};
    desc.InputWidth = source.Width;
    desc.InputHeight = source.Height;
    desc.OutputWidth = renderer->target_width;
    desc.OutputHeight = renderer->target_height;
    desc.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;
    HRESULT hr = renderer->video_device->CreateVideoProcessorEnumerator(&desc, &renderer->enumerator);
    if (SUCCEEDED(hr)) hr = renderer->video_device->CreateVideoProcessor(renderer->enumerator.Get(), 0, &renderer->processor);
    if (SUCCEEDED(hr) && renderer->chain) hr = renderer->chain->GetBuffer(0, IID_PPV_ARGS(&renderer->target));
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC output = {};
    output.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2D;
    if (SUCCEEDED(hr)) hr = renderer->video_device->CreateVideoProcessorOutputView(renderer->target.Get(),
        renderer->enumerator.Get(), &output, &renderer->output);
    if (SUCCEEDED(hr)) {
        renderer->source_width = source.Width;
        renderer->source_height = source.Height;
        renderer->video_context->VideoProcessorSetStreamAutoProcessingMode(renderer->processor.Get(), 0, FALSE);
        const D3D11_VIDEO_COLOR black = {{0.f, 0.f, 0.f, 1.f}};
        renderer->video_context->VideoProcessorSetOutputBackgroundColor(renderer->processor.Get(), FALSE, &black);
    }
    return hr;
}

HRESULT nm_renderer_present(NmRenderer* renderer, const NmDecodedSurface& frame) {
    if (!renderer || !frame.texture || !frame.sample) return E_POINTER;
    if (renderer->window) {
        RECT client = {};
        if (IsIconic(renderer->window) || !GetClientRect(renderer->window, &client) || client.right < 2 || client.bottom < 2) return S_FALSE;
        const auto width = static_cast<UINT>(client.right);
        const auto height = static_cast<UINT>(client.bottom);
        if (width != renderer->target_width || height != renderer->target_height) {
            renderer->output.Reset();
            renderer->target.Reset();
            HRESULT hr = renderer->chain->ResizeBuffers(0, width, height, DXGI_FORMAT_UNKNOWN, 0);
            if (FAILED(hr)) return hr;
            renderer->target_width = width;
            renderer->target_height = height;
        }
    }

    D3D11_TEXTURE2D_DESC source = {};
    frame.texture->GetDesc(&source);
    if (source.Format != DXGI_FORMAT_NV12 || !source.MipLevels ||
        frame.subresource / source.MipLevels >= source.ArraySize) return MF_E_INVALIDMEDIATYPE;
    const LONG source_width = frame.source.right - frame.source.left;
    const LONG source_height = frame.source.bottom - frame.source.top;
    if (frame.source.left < 0 || frame.source.top < 0 || source_width < 2 || source_height < 2
        || static_cast<UINT>(frame.source.right) > source.Width || static_cast<UINT>(frame.source.bottom) > source.Height) return E_INVALIDARG;
    if (!renderer->output || source.Width != renderer->source_width || source.Height != renderer->source_height) {
        HRESULT hr = configure(renderer, source);
        if (FAILED(hr)) return hr;
    }

    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC input_desc = {};
    input_desc.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
    input_desc.Texture2D.ArraySlice = frame.subresource / source.MipLevels;
    input_desc.Texture2D.MipSlice = frame.subresource % source.MipLevels;
    ComPtr<ID3D11VideoProcessorInputView> input;
    HRESULT hr = renderer->video_device->CreateVideoProcessorInputView(frame.texture, renderer->enumerator.Get(), &input_desc, &input);
    if (FAILED(hr)) return hr;

    const double scale = std::min(static_cast<double>(renderer->target_width) / source_width,
        static_cast<double>(renderer->target_height) / source_height);
    const LONG width = static_cast<LONG>(source_width * scale);
    const LONG height = static_cast<LONG>(source_height * scale);
    const LONG x = (static_cast<LONG>(renderer->target_width) - width) / 2;
    const LONG y = (static_cast<LONG>(renderer->target_height) - height) / 2;
    RECT dest = {x, y, x + width, y + height};
    RECT target = {0, 0, static_cast<LONG>(renderer->target_width), static_cast<LONG>(renderer->target_height)};
    auto* processor = renderer->processor.Get();
    auto* context = renderer->video_context.Get();
    D3D11_VIDEO_PROCESSOR_COLOR_SPACE input_color = {};
    input_color.YCbCr_Matrix = frame.bt709 ? TRUE : FALSE;
    input_color.Nominal_Range = frame.full_range ? D3D11_VIDEO_PROCESSOR_NOMINAL_RANGE_0_255 : D3D11_VIDEO_PROCESSOR_NOMINAL_RANGE_16_235;
    D3D11_VIDEO_PROCESSOR_COLOR_SPACE output_color = {};
    output_color.Nominal_Range = D3D11_VIDEO_PROCESSOR_NOMINAL_RANGE_0_255;
    context->VideoProcessorSetStreamColorSpace(processor, 0, &input_color);
    context->VideoProcessorSetOutputColorSpace(processor, &output_color);
    context->VideoProcessorSetStreamSourceRect(processor, 0, TRUE, &frame.source);
    context->VideoProcessorSetStreamDestRect(processor, 0, TRUE, &dest);
    context->VideoProcessorSetOutputTargetRect(processor, TRUE, &target);
    D3D11_VIDEO_PROCESSOR_STREAM stream = {};
    stream.Enable = TRUE;
    stream.pInputSurface = input.Get();
    hr = context->VideoProcessorBlt(processor, renderer->output.Get(), 0, 1, &stream);
    if (SUCCEEDED(hr) && renderer->chain) {
        hr = renderer->chain->Present(0, DXGI_PRESENT_DO_NOT_WAIT);
        if (hr == DXGI_ERROR_WAS_STILL_DRAWING || hr == DXGI_STATUS_OCCLUDED) return S_FALSE;
    }
    return hr;
}

HRESULT nm_renderer_wait_idle(NmRenderer* renderer) {
    if (!renderer) return E_POINTER;
    D3D11_QUERY_DESC desc = {D3D11_QUERY_EVENT, 0};
    ComPtr<ID3D11Query> query;
    HRESULT hr = renderer->device->CreateQuery(&desc, &query);
    if (FAILED(hr)) return hr;
    renderer->context->End(query.Get());
    renderer->context->Flush();
    const ULONGLONG deadline = GetTickCount64() + 2000;
    while ((hr = renderer->context->GetData(query.Get(), nullptr, 0, D3D11_ASYNC_GETDATA_DONOTFLUSH)) == S_FALSE) {
        if (GetTickCount64() >= deadline) return HRESULT_FROM_WIN32(ERROR_TIMEOUT);
        Sleep(1);
    }
    return hr;
}

void nm_renderer_destroy(NmRenderer* renderer) { delete renderer; }
