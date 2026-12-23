#define NOMINMAX
#include "decoder.h"
#include <mfapi.h>
#include <mfidl.h>
#include <mftransform.h>
#include <mferror.h>
#include <codecapi.h>
#include <icodecapi.h>
#include <wrl/client.h>
#include <new>
#include <algorithm>
#include <cstring>
#ifdef NM_DECODER_DEBUG
#include <cstdio>
#endif

using Microsoft::WRL::ComPtr;
struct NmDecoder {
    ComPtr<IMFTransform> transform;
    ComPtr<IMFDXGIDeviceManager> manager;
    ComPtr<IMFSample> scratch;
    ComPtr<IMFMediaBuffer> scratch_buffer;
    UINT width = 0, height = 0, fps = 0, coded_width = 0, coded_height = 0, crop_x = 0, crop_y = 0;
    LONG stride = 0;
    GUID subtype = {};
    bool bt709 = false, full_range = false;
};

static HRESULT select_output(NmDecoder* d) {
    for (DWORD i = 0;; ++i) {
        ComPtr<IMFMediaType> type;
        HRESULT hr = d->transform->GetOutputAvailableType(0, i, &type);
        if (hr == MF_E_NO_MORE_TYPES) return MF_E_INVALIDMEDIATYPE;
        if (FAILED(hr)) return hr;
        GUID subtype = {};
        if (FAILED(type->GetGUID(MF_MT_SUBTYPE, &subtype))) continue;
        if (subtype != MFVideoFormat_NV12 && subtype != MFVideoFormat_RGB32) continue;
        if (d->manager && subtype != MFVideoFormat_NV12) continue;
        UINT32 width = 0, height = 0;
        if (FAILED(MFGetAttributeSize(type.Get(), MF_MT_FRAME_SIZE, &width, &height))) continue;
#ifdef NM_DECODER_DEBUG
        std::printf("decoder output candidate %u x %u, subtype 0x%08lX\n", width, height, subtype.Data1);
#endif
        if (width < d->width || height < d->height || width > d->width + 64 || height > d->height + 64) continue;
        UINT crop_x = 0, crop_y = 0;
        MFVideoArea aperture = {}; UINT32 aperture_size = 0;
        if (SUCCEEDED(type->GetBlob(MF_MT_MINIMUM_DISPLAY_APERTURE, reinterpret_cast<BYTE*>(&aperture), sizeof(aperture), &aperture_size)) && aperture_size == sizeof(aperture)) {
            if (aperture.OffsetX.value < 0 || aperture.OffsetY.value < 0 || aperture.OffsetX.fract || aperture.OffsetY.fract ||
                aperture.Area.cx != static_cast<LONG>(d->width) || aperture.Area.cy != static_cast<LONG>(d->height)) continue;
            crop_x = static_cast<UINT>(aperture.OffsetX.value); crop_y = static_cast<UINT>(aperture.OffsetY.value);
        }
        if (crop_x + d->width > width || crop_y + d->height > height || (subtype == MFVideoFormat_NV12 && ((crop_x | crop_y) & 1))) continue;
        hr = d->transform->SetOutputType(0, type.Get(), 0);
        if (FAILED(hr)) continue;
        UINT32 stride = 0;
        if (FAILED(type->GetUINT32(MF_MT_DEFAULT_STRIDE, &stride))) {
            LONG computed = 0;
            hr = MFGetStrideForBitmapInfoHeader(subtype.Data1, width, &computed);
            if (FAILED(hr)) return hr;
            d->stride = computed;
        } else d->stride = static_cast<LONG>(stride);
        d->subtype = subtype;
        d->coded_width = width; d->coded_height = height; d->crop_x = crop_x; d->crop_y = crop_y;
        UINT32 matrix = 0, range = 0;
        d->bt709 = SUCCEEDED(type->GetUINT32(MF_MT_YUV_MATRIX, &matrix)) && matrix == MFVideoTransferMatrix_BT709;
        d->full_range = SUCCEEDED(type->GetUINT32(MF_MT_VIDEO_NOMINAL_RANGE, &range)) && range == MFNominalRange_0_255;
        d->scratch.Reset(); d->scratch_buffer.Reset();
        return S_OK;
    }
}

static HRESULT create_decoder(UINT width, UINT height, UINT fps, ID3D11Device* device, NmDecoder** result) {
    if (!result) return E_POINTER;
    *result = nullptr;
    if (!width || !height || width > 4096 || height > 4096 || static_cast<ULONGLONG>(width) * height > 3840ULL * 2160 || width % 2 || height % 2 || !fps) return E_INVALIDARG;
    NmDecoder* d = new (std::nothrow) NmDecoder();
    if (!d) return E_OUTOFMEMORY;
    d->width = width; d->height = height; d->fps = fps;
    MFT_REGISTER_TYPE_INFO in_type = { MFMediaType_Video, MFVideoFormat_H264 };
    IMFActivate** activations = nullptr; UINT32 count = 0;
    HRESULT hr = MFTEnumEx(MFT_CATEGORY_VIDEO_DECODER, MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER, &in_type, nullptr, &activations, &count);
    if (SUCCEEDED(hr) && device) {
        UINT reset_token = 0;
        hr = MFCreateDXGIDeviceManager(&reset_token, &d->manager);
        if (SUCCEEDED(hr)) hr = d->manager->ResetDevice(device, reset_token);
    }
    if (SUCCEEDED(hr)) {
        hr = MF_E_TOPO_CODEC_NOT_FOUND;
        for (UINT32 i = 0; i < count; ++i) {
            HRESULT activate = activations[i]->ActivateObject(IID_PPV_ARGS(&d->transform));
            if (SUCCEEDED(activate) && device) {
                ComPtr<IMFAttributes> attributes;
                UINT32 aware = FALSE;
                activate = d->transform->GetAttributes(&attributes);
                if (SUCCEEDED(activate)) activate = attributes->GetUINT32(MF_SA_D3D11_AWARE, &aware);
                if (SUCCEEDED(activate) && !aware) activate = E_NOINTERFACE;
                if (SUCCEEDED(activate)) activate = d->transform->ProcessMessage(
                    MFT_MESSAGE_SET_D3D_MANAGER, reinterpret_cast<ULONG_PTR>(d->manager.Get()));
            }
            if (SUCCEEDED(activate)) { hr = S_OK; break; }
            d->transform.Reset();
            activations[i]->ShutdownObject();
            hr = activate;
        }
    }
    for (UINT32 i = 0; i < count; ++i) activations[i]->Release();
    CoTaskMemFree(activations);
    ComPtr<ICodecAPI> codec;
    if (SUCCEEDED(hr) && SUCCEEDED(d->transform.As(&codec))) {
        VARIANT low_latency; VariantInit(&low_latency); low_latency.vt = VT_UI4; low_latency.ulVal = 1;
        HRESULT setting = codec->SetValue(&CODECAPI_AVLowLatencyMode, &low_latency);
#ifdef NM_DECODER_DEBUG
        std::printf("decoder low-latency setting: 0x%08lX\n", setting);
#else
        (void)setting;
#endif
    }
    ComPtr<IMFMediaType> input;
    if (SUCCEEDED(hr)) hr = MFCreateMediaType(&input);
    if (SUCCEEDED(hr)) hr = input->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video);
    if (SUCCEEDED(hr)) hr = input->SetGUID(MF_MT_SUBTYPE, MFVideoFormat_H264);
    if (SUCCEEDED(hr)) hr = input->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive);
    if (SUCCEEDED(hr)) hr = MFSetAttributeSize(input.Get(), MF_MT_FRAME_SIZE, width, height);
    if (SUCCEEDED(hr)) hr = MFSetAttributeRatio(input.Get(), MF_MT_FRAME_RATE, fps, 1);
    if (SUCCEEDED(hr)) hr = d->transform->SetInputType(0, input.Get(), 0);
    if (SUCCEEDED(hr)) hr = select_output(d);
    if (SUCCEEDED(hr)) hr = d->transform->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
    if (SUCCEEDED(hr)) hr = d->transform->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
    if (FAILED(hr)) { delete d; return hr; }
    *result = d; return S_OK;
}

HRESULT nm_decoder_create(UINT width, UINT height, UINT fps, NmDecoder** result) {
    return create_decoder(width, height, fps, nullptr, result);
}

HRESULT nm_decoder_create_d3d11(UINT width, UINT height, UINT fps, ID3D11Device* device, NmDecoder** result) {
    if (!device) return E_POINTER;
    return create_decoder(width, height, fps, device, result);
}

HRESULT nm_decoder_submit(NmDecoder* d, const BYTE* bytes, DWORD length, LONGLONG pts) {
    if (!d || !bytes) return E_POINTER;
    if (!length || length > 1024 * 1024) return E_INVALIDARG;
    ComPtr<IMFSample> sample; ComPtr<IMFMediaBuffer> buffer;
    HRESULT hr = MFCreateSample(&sample);
    if (SUCCEEDED(hr)) hr = MFCreateMemoryBuffer(length, &buffer);
    BYTE* target = nullptr;
    if (SUCCEEDED(hr)) hr = buffer->Lock(&target, nullptr, nullptr);
    if (SUCCEEDED(hr)) { std::memcpy(target, bytes, length); buffer->Unlock(); }
    if (SUCCEEDED(hr)) hr = buffer->SetCurrentLength(length);
    if (SUCCEEDED(hr)) hr = sample->AddBuffer(buffer.Get());
    if (SUCCEEDED(hr)) hr = sample->SetSampleTime(pts);
    if (SUCCEEDED(hr)) hr = sample->SetSampleDuration(10000000LL / d->fps);
    if (SUCCEEDED(hr)) hr = d->transform->ProcessInput(0, sample.Get(), 0);
    return hr == MF_E_NOTACCEPTING ? S_FALSE : hr;
}

static BYTE clamp(int value) { return static_cast<BYTE>(std::max(0, std::min(255, value))); }

static HRESULT poll_sample(NmDecoder* d, ComPtr<IMFSample>& sample, unsigned changes) {
    MFT_OUTPUT_STREAM_INFO info = {};
    HRESULT hr = d->transform->GetOutputStreamInfo(0, &info);
    if (FAILED(hr)) return hr;
    if (!(info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES))) {
        if (d->manager) return MF_E_INVALIDMEDIATYPE;
        if (!d->scratch) {
            ComPtr<IMFSample> scratch;
            ComPtr<IMFMediaBuffer> buffer;
            hr = MFCreateSample(&scratch);
            const DWORD minimum = d->coded_width * d->coded_height * 4;
            if (SUCCEEDED(hr)) {
                const DWORD capacity = std::max(info.cbSize, minimum);
                hr = info.cbAlignment
                    ? MFCreateAlignedMemoryBuffer(capacity, info.cbAlignment, &buffer)
                    : MFCreateMemoryBuffer(capacity, &buffer);
            }
            if (SUCCEEDED(hr)) hr = scratch->AddBuffer(buffer.Get());
            if (FAILED(hr)) return hr;
            d->scratch = scratch;
            d->scratch_buffer = buffer;
        }
        d->scratch->DeleteAllItems();
        d->scratch_buffer->SetCurrentLength(0);
        sample = d->scratch;
    }
    MFT_OUTPUT_DATA_BUFFER output = {}; output.pSample = sample.Get();
    DWORD status = 0;
    hr = d->transform->ProcessOutput(0, 1, &output, &status);
    if (output.pEvents) output.pEvents->Release();
    if (output.pSample != sample.Get()) sample.Attach(output.pSample);
    if (hr == MF_E_TRANSFORM_NEED_MORE_INPUT) return S_FALSE;
    if (hr == MF_E_TRANSFORM_STREAM_CHANGE) {
        if (changes >= 2) return MF_E_INVALIDMEDIATYPE;
        hr = select_output(d);
        sample.Reset();
        return SUCCEEDED(hr) ? poll_sample(d, sample, changes + 1) : hr;
    }
    if (FAILED(hr)) return hr;
    return sample ? S_OK : E_UNEXPECTED;
}

HRESULT nm_decoder_poll_surface(NmDecoder* d, NmDecodedSurface* surface) {
    if (!d || !surface) return E_POINTER;
    *surface = {};
    if (!d->manager) return E_INVALIDARG;
    ComPtr<IMFSample> sample;
    HRESULT hr = poll_sample(d, sample, 0);
    if (hr != S_OK) return hr;
    ComPtr<IMFMediaBuffer> buffer;
    ComPtr<IMFDXGIBuffer> dxgi;
    ComPtr<ID3D11Texture2D> texture;
    hr = sample->GetBufferByIndex(0, &buffer);
    if (SUCCEEDED(hr)) hr = buffer.As(&dxgi);
    if (SUCCEEDED(hr)) hr = dxgi->GetResource(IID_PPV_ARGS(&texture));
    if (SUCCEEDED(hr)) hr = dxgi->GetSubresourceIndex(&surface->subresource);
    if (FAILED(hr)) return hr;
    surface->source = { static_cast<LONG>(d->crop_x), static_cast<LONG>(d->crop_y),
        static_cast<LONG>(d->crop_x + d->width), static_cast<LONG>(d->crop_y + d->height) };
    surface->bt709 = d->bt709;
    surface->full_range = d->full_range;
    surface->texture = texture.Detach();
    surface->sample = sample.Detach();
    return S_OK;
}

HRESULT nm_decoder_poll(NmDecoder* d, BYTE** pixels, DWORD* length) {
    if (!d || !pixels || !length) return E_POINTER;
    *pixels = nullptr; *length = 0;
    ComPtr<IMFSample> sample;
    HRESULT hr = poll_sample(d, sample, 0);
    if (hr != S_OK) return hr;
    ComPtr<IMFMediaBuffer> contiguous;
    hr = sample->ConvertToContiguousBuffer(&contiguous);
    BYTE* raw = nullptr; DWORD size = 0;
    if (SUCCEEDED(hr)) hr = contiguous->Lock(&raw, nullptr, &size);
    if (FAILED(hr)) return hr;
    const size_t output_size = static_cast<size_t>(d->width) * d->height * 4;
    BYTE* result = static_cast<BYTE*>(CoTaskMemAlloc(output_size));
    if (!result) { contiguous->Unlock(); return E_OUTOFMEMORY; }
    const LONG abs_stride = d->stride < 0 ? -d->stride : d->stride;
    if (abs_stride <= 0 || (d->subtype == MFVideoFormat_NV12 && (abs_stride < static_cast<LONG>(d->coded_width) || size < static_cast<DWORD>(abs_stride) * (d->coded_height + d->coded_height / 2))) ||
        (d->subtype == MFVideoFormat_RGB32 && (abs_stride < static_cast<LONG>(d->coded_width * 4) || size < static_cast<DWORD>(abs_stride) * d->coded_height))) {
        CoTaskMemFree(result); contiguous->Unlock(); return MF_E_BUFFERTOOSMALL;
    }
    for (UINT y = 0; y < d->height; ++y) {
        BYTE* dest = result + static_cast<size_t>(y) * d->width * 4;
        if (d->subtype == MFVideoFormat_RGB32) {
            UINT line = d->stride < 0 ? d->coded_height - 1 - (y + d->crop_y) : y + d->crop_y;
            std::memcpy(dest, raw + static_cast<size_t>(line) * abs_stride + static_cast<size_t>(d->crop_x) * 4, static_cast<size_t>(d->width) * 4);
        } else {
            const BYTE* yrow = raw + static_cast<size_t>(y + d->crop_y) * abs_stride + d->crop_x;
            const BYTE* uv = raw + static_cast<size_t>(d->coded_height + (y + d->crop_y) / 2) * abs_stride + d->crop_x;
            for (UINT x = 0; x < d->width; ++x) {
                int c = std::max(0, static_cast<int>(yrow[x]) - 16), u = uv[x & ~1u] - 128, v = uv[(x & ~1u) + 1] - 128;
                dest[x * 4] = clamp((298 * c + 516 * u + 128) >> 8);
                dest[x * 4 + 1] = clamp((298 * c - 100 * u - 208 * v + 128) >> 8);
                dest[x * 4 + 2] = clamp((298 * c + 409 * v + 128) >> 8);
                dest[x * 4 + 3] = 255;
            }
        }
    }
    contiguous->Unlock(); *pixels = result; *length = static_cast<DWORD>(output_size); return S_OK;
}

HRESULT nm_decoder_flush(NmDecoder* d) {
    if (!d || !d->transform) return E_POINTER;
    HRESULT hr = d->transform->ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
    if (SUCCEEDED(hr)) hr = d->transform->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
    return hr;
}

void nm_decoder_destroy(NmDecoder* d) {
    if (!d) return;
    if (d->transform) { d->transform->ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0); d->transform->ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0); }
    delete d;
}
