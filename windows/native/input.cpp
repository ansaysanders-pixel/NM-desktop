#include "input.h"
#include <dxgi1_2.h>
#include <wrl/client.h>
#include <vector>
#include <new>

using Microsoft::WRL::ComPtr;
struct NmInput { RECT bounds; };

HRESULT nm_input_create(UINT adapter_index, UINT output_index, NmInput** input) {
    if (!input) return E_POINTER;
    *input = nullptr;
    ComPtr<IDXGIFactory1> factory; ComPtr<IDXGIAdapter1> adapter; ComPtr<IDXGIOutput> output;
    HRESULT hr = CreateDXGIFactory1(IID_PPV_ARGS(&factory));
    if (SUCCEEDED(hr)) hr = factory->EnumAdapters1(adapter_index, &adapter);
    if (SUCCEEDED(hr)) hr = adapter->EnumOutputs(output_index, &output);
    DXGI_OUTPUT_DESC desc = {};
    if (SUCCEEDED(hr)) hr = output->GetDesc(&desc);
    if (FAILED(hr)) return hr;
    NmInput* result = new (std::nothrow) NmInput();
    if (!result) return E_OUTOFMEMORY;
    result->bounds = desc.DesktopCoordinates;
    *input = result;
    return S_OK;
}

HRESULT nm_input_mouse(NmInput* input, UINT16 x, UINT16 y, NmMouseAction action) {
    if (!input) return E_POINTER;
    const LONGLONG left = GetSystemMetrics(SM_XVIRTUALSCREEN), top = GetSystemMetrics(SM_YVIRTUALSCREEN);
    const LONGLONG width = GetSystemMetrics(SM_CXVIRTUALSCREEN), height = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    const LONGLONG output_width = static_cast<LONGLONG>(input->bounds.right) - input->bounds.left;
    const LONGLONG output_height = static_cast<LONGLONG>(input->bounds.bottom) - input->bounds.top;
    if (width <= 1 || height <= 1 || output_width <= 0 || output_height <= 0) return E_FAIL;
    LONGLONG px = input->bounds.left + static_cast<LONGLONG>(x) * (output_width - 1) / 65535;
    LONGLONG py = input->bounds.top + static_cast<LONGLONG>(y) * (output_height - 1) / 65535;
    LONGLONG nx = (px - left) * 65535 / (width - 1), ny = (py - top) * 65535 / (height - 1);
    if (nx < 0) nx = 0; if (nx > 65535) nx = 65535;
    if (ny < 0) ny = 0; if (ny > 65535) ny = 65535;
    return nm_mouse(static_cast<UINT16>(nx), static_cast<UINT16>(ny), action);
}

void nm_input_destroy(NmInput* input) { delete input; }

static HRESULT inject(UINT count, INPUT* inputs) {
    SetLastError(ERROR_SUCCESS);
    if (SendInput(count, inputs, sizeof(INPUT)) == count) return S_OK;
    DWORD error = GetLastError();
    return HRESULT_FROM_WIN32(error == ERROR_SUCCESS ? ERROR_ACCESS_DENIED : error);
}

HRESULT nm_input_wheel(NmInput* input, UINT16 x, UINT16 y, INT16 delta) {
    if (!input) return E_POINTER;
    if (delta == 0 || delta < -2400 || delta > 2400) return E_INVALIDARG;
    const LONGLONG left = GetSystemMetrics(SM_XVIRTUALSCREEN), top = GetSystemMetrics(SM_YVIRTUALSCREEN);
    const LONGLONG width = GetSystemMetrics(SM_CXVIRTUALSCREEN), height = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    const LONGLONG output_width = static_cast<LONGLONG>(input->bounds.right) - input->bounds.left;
    const LONGLONG output_height = static_cast<LONGLONG>(input->bounds.bottom) - input->bounds.top;
    if (width <= 1 || height <= 1 || output_width <= 0 || output_height <= 0) return E_FAIL;
    LONGLONG px = input->bounds.left + static_cast<LONGLONG>(x) * (output_width - 1) / 65535;
    LONGLONG py = input->bounds.top + static_cast<LONGLONG>(y) * (output_height - 1) / 65535;
    LONGLONG nx = (px - left) * 65535 / (width - 1), ny = (py - top) * 65535 / (height - 1);
    if (nx < 0) nx = 0; if (nx > 65535) nx = 65535;
    if (ny < 0) ny = 0; if (ny > 65535) ny = 65535;
    INPUT ev = {};
    ev.type = INPUT_MOUSE;
    ev.mi.dx = static_cast<LONG>(nx);
    ev.mi.dy = static_cast<LONG>(ny);
    ev.mi.mouseData = static_cast<DWORD>(static_cast<LONG>(delta));
    ev.mi.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK | MOUSEEVENTF_WHEEL;
    return inject(1, &ev);
}

HRESULT nm_mouse(UINT16 x, UINT16 y, NmMouseAction action) {
    DWORD flag;
    switch (action) {
        case NM_MOVE: flag = 0; break;
        case NM_LEFT_DOWN: flag = MOUSEEVENTF_LEFTDOWN; break;
        case NM_LEFT_UP: flag = MOUSEEVENTF_LEFTUP; break;
        case NM_RIGHT_DOWN: flag = MOUSEEVENTF_RIGHTDOWN; break;
        case NM_RIGHT_UP: flag = MOUSEEVENTF_RIGHTUP; break;
        case NM_MIDDLE_DOWN: flag = MOUSEEVENTF_MIDDLEDOWN; break;
        case NM_MIDDLE_UP: flag = MOUSEEVENTF_MIDDLEUP; break;
        default: return E_INVALIDARG;
    }
    INPUT input = {};
    input.type = INPUT_MOUSE;
    input.mi.dx = x;
    input.mi.dy = y;
    input.mi.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK | flag;
    return inject(1, &input);
}

HRESULT nm_scancode(UINT16 scan, BOOL extended, BOOL down) {
    if (!scan || scan > 0xff) return E_INVALIDARG;
    INPUT input = {};
    input.type = INPUT_KEYBOARD;
    input.ki.wScan = scan;
    input.ki.dwFlags = KEYEVENTF_SCANCODE | (extended ? KEYEVENTF_EXTENDEDKEY : 0) | (down ? 0 : KEYEVENTF_KEYUP);
    return inject(1, &input);
}

HRESULT nm_text(const WCHAR* text, UINT length) {
    if (!text || !length || length > 1024) return E_INVALIDARG;
    try {
        std::vector<INPUT> input(static_cast<size_t>(length) * 2);
        for (UINT i = 0; i < length; ++i) {
            input[i * 2].type = INPUT_KEYBOARD;
            input[i * 2].ki.wScan = text[i];
            input[i * 2].ki.dwFlags = KEYEVENTF_UNICODE;
            input[i * 2 + 1] = input[i * 2];
            input[i * 2 + 1].ki.dwFlags |= KEYEVENTF_KEYUP;
        }
        return inject(length * 2, input.data());
    } catch (const std::bad_alloc&) { return E_OUTOFMEMORY; }
}
