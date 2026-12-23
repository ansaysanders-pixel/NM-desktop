#include "encoder.h"
#include <d3d11_1.h>
#include <dxgi1_2.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mftransform.h>
#include <mferror.h>
#include <codecapi.h>
#include <icodecapi.h>
#include <wrl/client.h>
#include <new>
#include <cstring>

using Microsoft::WRL::ComPtr;

struct NmEncoder {
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11VideoDevice> video_device;
    ComPtr<ID3D11VideoContext> video_context;
    ComPtr<ID3D11VideoProcessorEnumerator> enumerator;
    ComPtr<ID3D11VideoProcessor> processor;
    ComPtr<IMFDXGIDeviceManager> manager;
    ComPtr<IMFTransform> transform;
    ComPtr<IMFMediaEventGenerator> events;
    UINT source_width = 0, source_height = 0, width = 0, height = 0, fps = 0;
    UINT input_credits = 0, output_credits = 0;
};

static HRESULT create_type(const GUID& subtype, UINT width, UINT height, UINT fps, UINT bitrate, IMFMediaType** result) {
    ComPtr<IMFMediaType> type;
    HRESULT hr = MFCreateMediaType(&type);
    if (SUCCEEDED(hr)) hr = type->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video);
    if (SUCCEEDED(hr)) hr = type->SetGUID(MF_MT_SUBTYPE, subtype);
    if (SUCCEEDED(hr)) hr = type->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive);
    if (SUCCEEDED(hr)) hr = MFSetAttributeSize(type.Get(), MF_MT_FRAME_SIZE, width, height);
    if (SUCCEEDED(hr)) hr = MFSetAttributeRatio(type.Get(), MF_MT_FRAME_RATE, fps, 1);
    if (SUCCEEDED(hr)) hr = MFSetAttributeRatio(type.Get(), MF_MT_PIXEL_ASPECT_RATIO, 1, 1);
    if (SUCCEEDED(hr) && bitrate) hr = type->SetUINT32(MF_MT_AVG_BITRATE, bitrate);
    if (SUCCEEDED(hr)) *result = type.Detach();
    return hr;
}

static HRESULT pump(NmEncoder* encoder) {
    while (true) {
        ComPtr<IMFMediaEvent> event;
        HRESULT hr = encoder->events->GetEvent(MF_EVENT_FLAG_NO_WAIT, &event);
        if (hr == MF_E_NO_EVENTS_AVAILABLE) return S_OK;
        if (FAILED(hr)) return hr;
        HRESULT event_status = S_OK;
        hr = event->GetStatus(&event_status);
        if (FAILED(hr)) return hr;
        if (FAILED(event_status)) return event_status;
        MediaEventType type = MEUnknown;
        hr = event->GetType(&type);
        if (FAILED(hr)) return hr;
        if (type == METransformNeedInput) ++encoder->input_credits;
        else if (type == METransformHaveOutput) ++encoder->output_credits;
    }
}

HRESULT nm_encoder_create(ID3D11Device* device, UINT width, UINT height, UINT fps, UINT bitrate, NmEncoder** result) {
    return nm_encoder_create_scaled(device, width, height, width, height, fps, bitrate, result);
}

HRESULT nm_encoder_create_scaled(ID3D11Device* device, UINT source_width, UINT source_height, UINT width, UINT height,
    UINT fps, UINT bitrate, NmEncoder** result) {
    if (!device || !result) return E_POINTER;
    *result = nullptr;
    if (!source_width || !source_height || !width || !height || width % 2 || height % 2 || !fps || !bitrate) return E_INVALIDARG;
    NmEncoder* e = new (std::nothrow) NmEncoder();
    if (!e) return E_OUTOFMEMORY;
    e->device = device; e->width = width; e->height = height; e->fps = fps;
    e->source_width = source_width; e->source_height = source_height;
    HRESULT hr = device->QueryInterface(IID_PPV_ARGS(&e->video_device));
    ComPtr<ID3D11DeviceContext> immediate;
    device->GetImmediateContext(&immediate);
    if (SUCCEEDED(hr)) hr = immediate.As(&e->video_context);
    D3D11_VIDEO_PROCESSOR_CONTENT_DESC description = {};
    description.InputFrameFormat = D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE;
    description.InputFrameRate = { fps, 1 }; description.OutputFrameRate = { fps, 1 };
    description.InputWidth = source_width; description.InputHeight = source_height;
    description.OutputWidth = width; description.OutputHeight = height;
    description.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;
    if (SUCCEEDED(hr)) hr = e->video_device->CreateVideoProcessorEnumerator(&description, &e->enumerator);
    if (SUCCEEDED(hr)) hr = e->video_device->CreateVideoProcessor(e->enumerator.Get(), 0, &e->processor);
    if (SUCCEEDED(hr)) {
        RECT input = {0, 0, static_cast<LONG>(source_width), static_cast<LONG>(source_height)};
        RECT output_rect = {0, 0, static_cast<LONG>(width), static_cast<LONG>(height)};
        e->video_context->VideoProcessorSetStreamAutoProcessingMode(e->processor.Get(), 0, FALSE);
        e->video_context->VideoProcessorSetStreamSourceRect(e->processor.Get(), 0, TRUE, &input);
        e->video_context->VideoProcessorSetStreamDestRect(e->processor.Get(), 0, TRUE, &output_rect);
        e->video_context->VideoProcessorSetOutputTargetRect(e->processor.Get(), TRUE, &output_rect);
    }

    IMFActivate** activations = nullptr;
    UINT32 count = 0;
    MFT_REGISTER_TYPE_INFO out_type = { MFMediaType_Video, MFVideoFormat_H264 };
    if (SUCCEEDED(hr)) hr = MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER, nullptr, &out_type, &activations, &count);
    if (SUCCEEDED(hr) && count == 0) hr = MF_E_TOPO_CODEC_NOT_FOUND;
    if (SUCCEEDED(hr)) hr = activations[0]->ActivateObject(IID_PPV_ARGS(&e->transform));
    for (UINT32 i = 0; i < count; ++i) activations[i]->Release();
    CoTaskMemFree(activations);
    ComPtr<IMFAttributes> attributes;
    if (SUCCEEDED(hr)) hr = e->transform->GetAttributes(&attributes);
    if (SUCCEEDED(hr)) hr = attributes->SetUINT32(MF_TRANSFORM_ASYNC_UNLOCK, TRUE);
    UINT32 aware = FALSE;
    if (SUCCEEDED(hr)) hr = attributes->GetUINT32(MF_SA_D3D11_AWARE, &aware);
    if (SUCCEEDED(hr) && !aware) hr = E_NOINTERFACE;
    UINT token = 0;
    if (SUCCEEDED(hr)) hr = MFCreateDXGIDeviceManager(&token, &e->manager);
    if (SUCCEEDED(hr)) hr = e->manager->ResetDevice(device, token);
    if (SUCCEEDED(hr)) hr = e->transform->ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, reinterpret_cast<ULONG_PTR>(e->manager.Get()));
    ComPtr<ICodecAPI> codec;
    if (SUCCEEDED(hr) && SUCCEEDED(e->transform.As(&codec))) {
        VARIANT value; VariantInit(&value); value.vt = VT_UI4; value.ulVal = 1;
        codec->SetValue(&CODECAPI_AVLowLatencyMode, &value);
        value.vt = VT_UI4; value.ulVal = 0;
        codec->SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &value);
        value.ulVal = eAVEncCommonRateControlMode_CBR;
        codec->SetValue(&CODECAPI_AVEncCommonRateControlMode, &value);
        value.ulVal = fps;
        codec->SetValue(&CODECAPI_AVEncMPVGOPSize, &value);
    }
    ComPtr<IMFMediaType> encoded, input;
    if (SUCCEEDED(hr)) hr = create_type(MFVideoFormat_H264, width, height, fps, bitrate, &encoded);
    if (SUCCEEDED(hr)) hr = e->transform->SetOutputType(0, encoded.Get(), 0);
    if (SUCCEEDED(hr)) hr = create_type(MFVideoFormat_NV12, width, height, fps, 0, &input);
    if (SUCCEEDED(hr)) hr = e->transform->SetInputType(0, input.Get(), 0);
    if (SUCCEEDED(hr)) hr = e->transform.As(&e->events);
    if (SUCCEEDED(hr)) hr = e->transform->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
    if (SUCCEEDED(hr)) hr = e->transform->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
    if (FAILED(hr)) { delete e; return hr; }
    *result = e;
    return S_OK;
}

HRESULT nm_encoder_submit(NmEncoder* e, ID3D11Texture2D* bgra, LONGLONG pts) {
    if (!e || !bgra) return E_POINTER;
    HRESULT hr = pump(e);
    if (FAILED(hr)) return hr;
    if (!e->input_credits) return S_FALSE;
    D3D11_TEXTURE2D_DESC source = {}; bgra->GetDesc(&source);
    if (source.Width != e->source_width || source.Height != e->source_height || source.Format != DXGI_FORMAT_B8G8R8A8_UNORM) return E_INVALIDARG;
    D3D11_TEXTURE2D_DESC desc = {};
    desc.Width = e->width; desc.Height = e->height; desc.MipLevels = 1; desc.ArraySize = 1;
    desc.Format = DXGI_FORMAT_NV12; desc.SampleDesc.Count = 1; desc.Usage = D3D11_USAGE_DEFAULT;
    desc.BindFlags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
    ComPtr<ID3D11Texture2D> nv12;
    hr = e->device->CreateTexture2D(&desc, nullptr, &nv12);
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC in_desc = {}; in_desc.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC out_desc = {}; out_desc.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2D;
    ComPtr<ID3D11VideoProcessorInputView> in_view;
    ComPtr<ID3D11VideoProcessorOutputView> out_view;
    if (SUCCEEDED(hr)) hr = e->video_device->CreateVideoProcessorInputView(bgra, e->enumerator.Get(), &in_desc, &in_view);
    if (SUCCEEDED(hr)) hr = e->video_device->CreateVideoProcessorOutputView(nv12.Get(), e->enumerator.Get(), &out_desc, &out_view);
    D3D11_VIDEO_PROCESSOR_STREAM stream = {}; stream.Enable = TRUE; stream.pInputSurface = in_view.Get();
    if (SUCCEEDED(hr)) hr = e->video_context->VideoProcessorBlt(e->processor.Get(), out_view.Get(), 0, 1, &stream);
    ComPtr<IMFMediaBuffer> buffer; ComPtr<IMFSample> sample;
    if (SUCCEEDED(hr)) hr = MFCreateDXGISurfaceBuffer(__uuidof(ID3D11Texture2D), nv12.Get(), 0, FALSE, &buffer);
    if (SUCCEEDED(hr)) hr = MFCreateSample(&sample);
    if (SUCCEEDED(hr)) hr = sample->AddBuffer(buffer.Get());
    if (SUCCEEDED(hr)) hr = sample->SetSampleTime(pts);
    if (SUCCEEDED(hr)) hr = sample->SetSampleDuration(10000000LL / e->fps);
    if (SUCCEEDED(hr)) hr = e->transform->ProcessInput(0, sample.Get(), 0);
    if (SUCCEEDED(hr)) --e->input_credits;
    return hr;
}

HRESULT nm_encoder_request_keyframe(NmEncoder* e) {
    if (!e) return E_POINTER;
    ComPtr<ICodecAPI> codec;
    HRESULT hr = e->transform.As(&codec);
    if (FAILED(hr)) return hr;
    VARIANT value; VariantInit(&value); value.vt = VT_UI4; value.ulVal = 1;
    return codec->SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &value);
}

HRESULT nm_encoder_set_bitrate(NmEncoder* e, UINT bitrate) {
    if (!e) return E_POINTER;
    if (bitrate < 100000 || bitrate > 100000000) return E_INVALIDARG;
    ComPtr<ICodecAPI> codec;
    HRESULT hr = e->transform.As(&codec);
    if (FAILED(hr)) return hr;
    VARIANT value; VariantInit(&value); value.vt = VT_UI4; value.ulVal = bitrate;
    return codec->SetValue(&CODECAPI_AVEncCommonMeanBitRate, &value);
}

HRESULT nm_encoder_poll(NmEncoder* e, BYTE** data, DWORD* size, LONGLONG* pts, BOOL* keyframe) {
    if (!e || !data || !size || !pts || !keyframe) return E_POINTER;
    *data = nullptr; *size = 0; *pts = 0; *keyframe = FALSE;
    HRESULT hr = pump(e);
    if (FAILED(hr)) return hr;
    if (!e->output_credits) return S_FALSE;
    MFT_OUTPUT_STREAM_INFO info = {};
    hr = e->transform->GetOutputStreamInfo(0, &info);
    if (FAILED(hr)) return hr;
    ComPtr<IMFSample> provided;
    if (!(info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES))) {
        ComPtr<IMFMediaBuffer> allocated;
        hr = MFCreateSample(&provided);
        if (SUCCEEDED(hr)) hr = MFCreateMemoryBuffer(info.cbSize, &allocated);
        if (SUCCEEDED(hr)) hr = provided->AddBuffer(allocated.Get());
        if (FAILED(hr)) return hr;
    }
    MFT_OUTPUT_DATA_BUFFER output = {}; output.dwStreamID = 0; output.pSample = provided.Get();
    DWORD status = 0;
    hr = e->transform->ProcessOutput(0, 1, &output, &status);
    if (output.pEvents) output.pEvents->Release();
    if (FAILED(hr)) return hr;
    --e->output_credits;
    ComPtr<IMFSample> result;
    if (provided) result = provided;
    else result.Attach(output.pSample);
    if (!result) return E_UNEXPECTED;
    ComPtr<IMFMediaBuffer> buffer;
    hr = result->ConvertToContiguousBuffer(&buffer);
    BYTE* bytes = nullptr; DWORD actual = 0;
    if (SUCCEEDED(hr)) hr = buffer->Lock(&bytes, nullptr, &actual);
    if (FAILED(hr)) return hr;
    BYTE* copy = static_cast<BYTE*>(CoTaskMemAlloc(actual));
    if (!copy) { buffer->Unlock(); return E_OUTOFMEMORY; }
    std::memcpy(copy, bytes, actual); buffer->Unlock();
    *data = copy; *size = actual;
    result->GetSampleTime(pts);
    UINT32 clean = 0; if (SUCCEEDED(result->GetUINT32(MFSampleExtension_CleanPoint, &clean))) *keyframe = clean != 0;
    return S_OK;
}

void nm_encoder_destroy(NmEncoder* e) {
    if (!e) return;
    if (e->transform) { e->transform->ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0); e->transform->ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0); }
    delete e;
}
