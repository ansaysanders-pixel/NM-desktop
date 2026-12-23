#define NOMINMAX
#include "viewer.h"
#include "decoder.h"
#include "renderer.h"
#include <mferror.h>
#include <new>
#include <algorithm>
#include <deque>
#include <string>
#include <cstdio>
#include <cstring>
#include <windowsx.h>

struct NmViewer { HWND window = nullptr; NmDecoder* decoder = nullptr; UINT width = 0, height = 0; bool closed = false, allow_input = false;
    bool buttons[3] = {}; bool keys[256] = {}; UINT keyscan[256] = {}, keyflags[256] = {}; UINT last_x = 0, last_y = 0;
    BYTE* pixels = nullptr;
    NmRenderer* renderer = nullptr;
    NmDecodedSurface surface = {};
    bool renderer_failed = false, waiting_keyframe = false;
    std::deque<NmViewerEvent> events; std::string path = "Connecting";
    ULONGLONG fps_start = 0, decoded = 0, presented = 0, last_presented_frame = 0, last_decoded = 0, last_presented = 0;
};
static const wchar_t* CLASS_NAME = L"NMDesktopRemoteViewerV1";

static void release_surface(NmDecodedSurface& surface) {
    if (surface.texture) surface.texture->Release();
    if (surface.sample) surface.sample->Release();
    surface = {};
}

static void count_present(NmViewer* viewer) {
    if (viewer->last_presented_frame != viewer->decoded) {
        viewer->last_presented_frame = viewer->decoded;
        ++viewer->presented;
    }
}

static void queue(NmViewer* v, NmViewerEvent event) {
    if (v->closed) return;
    if (event.kind == 1 && event.c == 0 && !v->events.empty() && v->events.back().kind == 1 && v->events.back().c == 0) { v->events.back() = event; return; }
    // Terminate the session on overflow: the host releases held input when its
    // connection closes. Avoid recursive DestroyWindow calls from focus events.
    if (v->events.size() >= 256) { v->closed = true; return; }
    try { v->events.push_back(event); }
    catch (const std::bad_alloc&) { v->closed = true; }
}

static bool position(NmViewer* v, int px, int py, bool clamp, UINT* x, UINT* y) {
    RECT area = {}; GetClientRect(v->window, &area);
    if (area.right <= 0 || area.bottom <= 0) return false;
    const double scale = std::min(static_cast<double>(area.right) / v->width, static_cast<double>(area.bottom) / v->height);
    const int width = static_cast<int>(v->width * scale), height = static_cast<int>(v->height * scale);
    if (width <= 1 || height <= 1) return false;
    const int left = (area.right - width) / 2, top = (area.bottom - height) / 2;
    if (!clamp && (px < left || py < top || px >= left + width || py >= top + height)) return false;
    px = std::max(0, std::min(width - 1, px - left)); py = std::max(0, std::min(height - 1, py - top));
    *x = static_cast<UINT>(static_cast<LONGLONG>(px) * 65535 / (width - 1));
    *y = static_cast<UINT>(static_cast<LONGLONG>(py) * 65535 / (height - 1));
    return true;
}

static void release_inputs(NmViewer* v, bool keys) {
    for (UINT i = 0; i < 3; ++i) if (v->buttons[i]) { queue(v, {1, v->last_x, v->last_y, i * 2 + 2}); v->buttons[i] = false; }
    if (keys) for (UINT i = 0; i < 256; ++i) if (v->keys[i]) { queue(v, {2, v->keyscan[i], v->keyflags[i], 0}); v->keys[i] = false; }
}

static LRESULT CALLBACK window_proc(HWND window, UINT message, WPARAM wparam, LPARAM lparam) {
    NmViewer* viewer = reinterpret_cast<NmViewer*>(GetWindowLongPtrW(window, GWLP_USERDATA));
    if (message == WM_NCCREATE) {
        auto* create = reinterpret_cast<CREATESTRUCTW*>(lparam);
        viewer = static_cast<NmViewer*>(create->lpCreateParams);
        SetWindowLongPtrW(window, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(viewer));
    }
    if (!viewer) return DefWindowProcW(window, message, wparam, lparam);
    if (viewer->allow_input) {
        switch (message) {
            case WM_MOUSEMOVE: case WM_LBUTTONDOWN: case WM_LBUTTONUP: case WM_RBUTTONDOWN: case WM_RBUTTONUP: case WM_MBUTTONDOWN: case WM_MBUTTONUP: {
                const bool held = viewer->buttons[0] || viewer->buttons[1] || viewer->buttons[2];
                UINT x = 0, y = 0;
                if (!position(viewer, GET_X_LPARAM(lparam), GET_Y_LPARAM(lparam), held, &x, &y)) return 0;
                viewer->last_x = x; viewer->last_y = y;
                UINT action = 0;
                if (message == WM_LBUTTONDOWN) { action = 1; viewer->buttons[0] = true; SetCapture(window); }
                if (message == WM_LBUTTONUP && viewer->buttons[0]) { action = 2; viewer->buttons[0] = false; }
                if (message == WM_RBUTTONDOWN) { action = 3; viewer->buttons[1] = true; SetCapture(window); }
                if (message == WM_RBUTTONUP && viewer->buttons[1]) { action = 4; viewer->buttons[1] = false; }
                if (message == WM_MBUTTONDOWN) { action = 5; viewer->buttons[2] = true; SetCapture(window); }
                if (message == WM_MBUTTONUP && viewer->buttons[2]) { action = 6; viewer->buttons[2] = false; }
                queue(viewer, {1, x, y, action});
                if (!viewer->buttons[0] && !viewer->buttons[1] && !viewer->buttons[2] && GetCapture() == window) ReleaseCapture();
                return 0;
            }
            case WM_MOUSEWHEEL: {
                POINT pt = { GET_X_LPARAM(lparam), GET_Y_LPARAM(lparam) };
                ScreenToClient(window, &pt);
                UINT x = viewer->last_x, y = viewer->last_y;
                if (position(viewer, pt.x, pt.y, true, &x, &y)) {
                    viewer->last_x = x; viewer->last_y = y;
                }
                int delta = GET_WHEEL_DELTA_WPARAM(wparam);
                if (delta < -2400) delta = -2400;
                if (delta > 2400) delta = 2400;
                if (delta != 0) queue(viewer, {4, x, y, static_cast<UINT>(static_cast<UINT16>(static_cast<INT16>(delta)))});
                return 0;
            }
            case WM_KEYDOWN: case WM_SYSKEYDOWN: case WM_KEYUP: case WM_SYSKEYUP: {
                UINT vk = static_cast<UINT>(wparam);
                if (vk >= 256) return 0;
                bool down = message == WM_KEYDOWN || message == WM_SYSKEYDOWN;
                bool shortcut = (GetKeyState(VK_CONTROL) & 0x8000) || (GetKeyState(VK_MENU) & 0x8000);
                bool special = vk < VK_SPACE || vk == VK_DELETE || (vk >= VK_PRIOR && vk <= VK_DOWN) || (vk >= VK_F1 && vk <= VK_F24) || vk == VK_LWIN || vk == VK_RWIN;
                UINT scan = (static_cast<UINT>(lparam) >> 16) & 0xff;
                UINT extended = (static_cast<UINT>(lparam) >> 24) & 1;
                if (down && scan && (special || shortcut)) { viewer->keys[vk] = true; viewer->keyscan[vk] = scan; viewer->keyflags[vk] = extended; queue(viewer, {2, scan, extended, 1}); }
                else if (!down && viewer->keys[vk]) { queue(viewer, {2, viewer->keyscan[vk], viewer->keyflags[vk], 0}); viewer->keys[vk] = false; }
                if (special || shortcut || viewer->keys[vk]) return 0;
                return DefWindowProcW(window, message, wparam, lparam);
            }
            case WM_CHAR:
                if (wparam >= 32 && wparam != 127 && wparam <= 0xffff && !(GetKeyState(VK_CONTROL) & 0x8000) && !(GetKeyState(VK_MENU) & 0x8000)) queue(viewer, {3, static_cast<UINT>(wparam), 0, 0});
                return 0;
            case WM_SYSCHAR: return 0;
            case WM_KILLFOCUS: release_inputs(viewer, true); break;
            case WM_CAPTURECHANGED: release_inputs(viewer, false); break;
        }
    }
    switch (message) {
        case WM_ERASEBKGND: return 1;
        case WM_PAINT: {
            PAINTSTRUCT paint = {}; HDC dc = BeginPaint(window, &paint);
            RECT area = {}; GetClientRect(window, &area);
            if (viewer->renderer) {
                if (viewer->surface.texture && !viewer->renderer_failed) {
                    HRESULT hr = nm_renderer_present(viewer->renderer, viewer->surface);
                    if (hr == S_OK) count_present(viewer);
                    else if (FAILED(hr)) viewer->renderer_failed = true;
                } else FillRect(dc, &area, static_cast<HBRUSH>(GetStockObject(BLACK_BRUSH)));
                EndPaint(window, &paint);
                return 0;
            }
            FillRect(dc, &area, static_cast<HBRUSH>(GetStockObject(BLACK_BRUSH)));
            if (viewer->pixels && area.right > 0 && area.bottom > 0) {
                const double scale = std::min(static_cast<double>(area.right) / viewer->width, static_cast<double>(area.bottom) / viewer->height);
                const int width = static_cast<int>(viewer->width * scale), height = static_cast<int>(viewer->height * scale);
                const int x = (area.right - width) / 2, y = (area.bottom - height) / 2;
                BITMAPINFO bitmap = {}; bitmap.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
                bitmap.bmiHeader.biWidth = static_cast<LONG>(viewer->width); bitmap.bmiHeader.biHeight = -static_cast<LONG>(viewer->height);
                bitmap.bmiHeader.biPlanes = 1; bitmap.bmiHeader.biBitCount = 32; bitmap.bmiHeader.biCompression = BI_RGB;
                SetStretchBltMode(dc, COLORONCOLOR);
                const int lines = StretchDIBits(dc, x, y, width, height, 0, 0, viewer->width, viewer->height, viewer->pixels, &bitmap, DIB_RGB_COLORS, SRCCOPY);
                if (lines > 0) count_present(viewer);
            }
            EndPaint(window, &paint); return 0;
        }
        case WM_SIZE: InvalidateRect(window, nullptr, FALSE); return 0;
        case WM_CLOSE: DestroyWindow(window); return 0;
        case WM_DESTROY: viewer->closed = true; viewer->window = nullptr; return 0;
        default: return DefWindowProcW(window, message, wparam, lparam);
    }
}

HRESULT nm_viewer_create(UINT width, UINT height, BOOL allow_input, NmViewer** result) {
    if (!result) return E_POINTER;
    *result = nullptr;
    NmViewer* viewer = new (std::nothrow) NmViewer();
    if (!viewer) return E_OUTOFMEMORY;
    viewer->width = width; viewer->height = height; viewer->allow_input = allow_input != FALSE;
    HRESULT hr = S_OK;
    HINSTANCE instance = GetModuleHandleW(nullptr);
    WNDCLASSEXW cls = {}; cls.cbSize = sizeof(cls); cls.lpfnWndProc = window_proc; cls.hInstance = instance;
    cls.hCursor = LoadCursorW(nullptr, MAKEINTRESOURCEW(32512)); cls.lpszClassName = CLASS_NAME;
    if (!RegisterClassExW(&cls) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) {
        hr = HRESULT_FROM_WIN32(GetLastError()); delete viewer; return hr;
    }
    RECT work = {}; SystemParametersInfoW(SPI_GETWORKAREA, 0, &work, 0);
    const int max_w = (work.right - work.left) * 4 / 5, max_h = (work.bottom - work.top) * 4 / 5;
    const double scale = std::min(static_cast<double>(max_w) / width, static_cast<double>(max_h) / height);
    RECT size = { 0, 0, static_cast<LONG>(width * scale), static_cast<LONG>(height * scale) };
    const DWORD style = WS_OVERLAPPEDWINDOW;
    AdjustWindowRect(&size, style, FALSE);
    viewer->window = CreateWindowExW(0, CLASS_NAME, viewer->allow_input ? L"NM Desktop - Remote Control" : L"NM Desktop - Remote Screen (View Only)", style,
        CW_USEDEFAULT, CW_USEDEFAULT, size.right - size.left, size.bottom - size.top, nullptr, nullptr, instance, viewer);
    if (!viewer->window) { hr = HRESULT_FROM_WIN32(GetLastError()); delete viewer; return hr; }
    RECT client = {};
    GetClientRect(viewer->window, &client);
    // The GPU decoder and renderer share one device, so decoded NV12 surfaces
    // can go directly to the video processor with no copy to system memory.
    hr = nm_renderer_create(viewer->window, client.right, client.bottom, &viewer->renderer);
    if (SUCCEEDED(hr)) hr = nm_decoder_create_d3d11(width, height, 60, nm_renderer_device(viewer->renderer), &viewer->decoder);
    if (FAILED(hr)) {
        nm_renderer_destroy(viewer->renderer);
        viewer->renderer = nullptr;
        hr = nm_decoder_create(width, height, 60, &viewer->decoder);
    }
    if (FAILED(hr)) { nm_viewer_destroy(viewer); return hr; }
    ShowWindow(viewer->window, SW_SHOWNORMAL); UpdateWindow(viewer->window);
    viewer->fps_start = GetTickCount64();
    *result = viewer; return S_OK;
}

static HRESULT drain(NmViewer* viewer) {
    bool updated = false;
    for (;;) {
        HRESULT hr;
        if (viewer->renderer) {
            NmDecodedSurface surface = {};
            hr = nm_decoder_poll_surface(viewer->decoder, &surface);
            if (hr == S_OK) {
                release_surface(viewer->surface);
                viewer->surface = surface;
            }
        } else {
            BYTE* pixels = nullptr; DWORD length = 0;
            hr = nm_decoder_poll(viewer->decoder, &pixels, &length);
            if (hr == S_OK) {
                CoTaskMemFree(viewer->pixels);
                viewer->pixels = pixels;
            }
        }
        if (hr == S_FALSE) break;
        if (FAILED(hr)) return hr;
        updated = true;
        ++viewer->decoded;
    }
    if (updated && viewer->window) InvalidateRect(viewer->window, nullptr, FALSE);
    return S_OK;
}

static HRESULT decode(NmViewer* viewer, const BYTE* bytes, DWORD length, LONGLONG pts) {
    HRESULT hr = nm_decoder_submit(viewer->decoder, bytes, length, pts);
    if (hr == S_FALSE) { hr = drain(viewer); if (SUCCEEDED(hr)) hr = nm_decoder_submit(viewer->decoder, bytes, length, pts); }
    if (hr == S_FALSE) return MF_E_NOTACCEPTING;
    if (SUCCEEDED(hr)) hr = drain(viewer);
    return hr;
}

static HRESULT switch_to_software(NmViewer* viewer) {
    release_surface(viewer->surface);
    nm_decoder_destroy(viewer->decoder);
    viewer->decoder = nullptr;
    nm_renderer_destroy(viewer->renderer);
    viewer->renderer = nullptr;
    viewer->renderer_failed = false;
    viewer->waiting_keyframe = true;
    return nm_decoder_create(viewer->width, viewer->height, 60, &viewer->decoder);
}

HRESULT nm_viewer_resync(NmViewer* viewer) {
    if (!viewer) return E_POINTER;
    release_surface(viewer->surface);
    viewer->waiting_keyframe = true;
    HRESULT hr = nm_decoder_flush(viewer->decoder);
    if (FAILED(hr)) hr = switch_to_software(viewer);
    return hr;
}

HRESULT nm_viewer_submit(NmViewer* viewer, const BYTE* bytes, DWORD length, LONGLONG pts, BOOL keyframe) {
    if (!viewer || !bytes) return E_POINTER;
    if (viewer->renderer_failed) {
        HRESULT hr = switch_to_software(viewer);
        if (FAILED(hr)) return hr;
    }
    if (viewer->waiting_keyframe && !keyframe) return S_FALSE;
    viewer->waiting_keyframe = false;
    HRESULT hr = decode(viewer, bytes, length, pts);
    if (FAILED(hr) && viewer->renderer) {
        hr = switch_to_software(viewer);
        if (FAILED(hr)) return hr;
        if (!keyframe) return S_FALSE;
        viewer->waiting_keyframe = false;
        hr = decode(viewer, bytes, length, pts);
    }
    return hr;
}

HRESULT nm_viewer_pump(NmViewer* viewer) {
    if (!viewer) return E_POINTER;
    MSG msg = {};
    while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) { TranslateMessage(&msg); DispatchMessageW(&msg); }
    ULONGLONG now = GetTickCount64();
    if (viewer->window && now - viewer->fps_start >= 1000) {
        const double to_fps = 1000.0 / static_cast<double>(now - viewer->fps_start);
        const double decoded_fps = (viewer->decoded - viewer->last_decoded) * to_fps;
        const double presented_fps = (viewer->presented - viewer->last_presented) * to_fps;
        char title[256] = {};
        sprintf_s(title, "NM Desktop - %s - %.1f fps (draw) | %.1f (decode %s) | %s",
            viewer->allow_input ? "Control" : "View only", presented_fps, decoded_fps, viewer->renderer ? "GPU" : "CPU", viewer->path.c_str());
        SetWindowTextA(viewer->window, title);
        viewer->last_presented = viewer->presented;
        viewer->last_decoded = viewer->decoded;
        viewer->fps_start = now;
    }
    return viewer->closed ? S_FALSE : S_OK;
}

HRESULT nm_viewer_set_path(NmViewer* viewer, const char* text) {
    if (!viewer || !text) return E_POINTER;
    try { viewer->path.assign(text, std::min<size_t>(std::strlen(text), 120)); }
    catch (const std::bad_alloc&) { return E_OUTOFMEMORY; }
    return S_OK;
}

HRESULT nm_viewer_next_event(NmViewer* viewer, NmViewerEvent* event) {
    if (!viewer || !event) return E_POINTER;
    if (viewer->events.empty()) return S_FALSE;
    *event = viewer->events.front(); viewer->events.pop_front(); return S_OK;
}

HRESULT nm_viewer_stats(NmViewer* viewer, NmViewerStats* stats) {
    if (!viewer || !stats) return E_POINTER;
    *stats = {viewer->decoded, viewer->presented, viewer->renderer != nullptr};
    return S_OK;
}

void nm_viewer_destroy(NmViewer* viewer) {
    if (!viewer) return;
    if (viewer->window) DestroyWindow(viewer->window);
    CoTaskMemFree(viewer->pixels);
    release_surface(viewer->surface);
    nm_decoder_destroy(viewer->decoder);
    nm_renderer_destroy(viewer->renderer);
    delete viewer;
}
