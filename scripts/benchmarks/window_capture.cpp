// Windows-only observer for a synthetic chart child. No desktop capture,
// files, raw image export or global input. The Python owner holds the child
// process handle until the session closes, preventing PID reuse.
#include <windows.h>
#include <dwmapi.h>
#include <d3d11.h>
#include <windows.graphics.capture.interop.h>
#include <windows.graphics.directx.direct3d11.interop.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Graphics.Capture.h>
#include <winrt/Windows.Graphics.DirectX.Direct3D11.h>
#include <algorithm>
#include <cstdint>
#include <memory>
#include <string_view>

using namespace winrt;
using namespace winrt::Windows::Graphics::Capture;
using namespace winrt::Windows::Graphics::DirectX;
using namespace winrt::Windows::Graphics::DirectX::Direct3D11;

namespace {
struct Target {
    DWORD pid;
    HWND hwnd = nullptr;
    unsigned matches = 0;
};

BOOL CALLBACK match(HWND window, LPARAM arg) {
    auto& target = *reinterpret_cast<Target*>(arg);
    DWORD pid = 0;
    GetWindowThreadProcessId(window, &pid);
    if (pid != target.pid || !IsWindowVisible(window)) return TRUE;
    wchar_t title[128]{};
    GetWindowTextW(window, title, 128);
    const std::wstring_view caption(title);
    if (caption == L"OBDium | Slint preview" || caption == L"OBDium \u00b7 Synthetic chart") {
        target.hwnd = window;
        ++target.matches;
    }
    return TRUE;
}

void require(bool ok) {
    if (!ok) throw hresult_error(E_INVALIDARG);
}

struct Observer {
    Target target;
    RECT bounds{};
    POINT client{};
    com_ptr<ID3D11Device> device;
    com_ptr<ID3D11DeviceContext> context;
    com_ptr<ID3D11Texture2D> staging;
    GraphicsCaptureItem item{nullptr};
    Direct3D11CaptureFramePool pool{nullptr};
    GraphicsCaptureSession session{nullptr};

    Observer(DWORD pid, int width, int height) : target{pid} {
        require(GraphicsCaptureSession::IsSupported() && pid != 0);
        EnumWindows(match, reinterpret_cast<LPARAM>(&target));
        require(target.matches == 1 && !IsIconic(target.hwnd));
        RECT rect{};
        check_bool(GetClientRect(target.hwnd, &rect));
        require(rect.right == width && rect.bottom == height);
        check_bool(ClientToScreen(target.hwnd, &client));
        check_hresult(DwmGetWindowAttribute(target.hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &bounds, sizeof(bounds)));
        auto factory = get_activation_factory<GraphicsCaptureItem, IGraphicsCaptureItemInterop>();
        check_hresult(factory->CreateForWindow(target.hwnd, guid_of<GraphicsCaptureItem>(), put_abi(item)));
        const auto size = item.Size();
        require(size.Width == bounds.right - bounds.left && size.Height == bounds.bottom - bounds.top);
        require(size.Width > 0 && size.Height > 0 && size.Width <= 2048 && size.Height <= 1200);

        check_hresult(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT, nullptr, 0, D3D11_SDK_VERSION,
            device.put(), nullptr, context.put()));
        auto dxgi = device.as<IDXGIDevice>();
        com_ptr<::IInspectable> surface;
        check_hresult(CreateDirect3D11DeviceFromDXGIDevice(dxgi.get(), surface.put()));
        pool = Direct3D11CaptureFramePool::CreateFreeThreaded(surface.as<IDirect3DDevice>(),
            DirectXPixelFormat::B8G8R8A8UIntNormalized, 4, size);
        session = pool.CreateCaptureSession(item);
        session.IsCursorCaptureEnabled(false);
        session.StartCapture();
    }

    HRESULT next(int x, int y, int width, int height, int64_t& at, uint64_t& digest) {
        auto frame = pool.TryGetNextFrame();
        if (!frame) return S_FALSE;
        DWORD pid = 0;
        GetWindowThreadProcessId(target.hwnd, &pid);
        require(pid == target.pid && IsWindowVisible(target.hwnd) && !IsIconic(target.hwnd));
        POINT origin{};
        check_bool(ClientToScreen(target.hwnd, &origin));
        require(client.x == origin.x && client.y == origin.y);
        auto size = frame.ContentSize();
        require(size == item.Size() && size.Width == bounds.right - bounds.left &&
                size.Height == bounds.bottom - bounds.top);
        require(x >= 0 && x < 2048 && y >= 0 && y < 1200);
        require(width > 0 && width <= 2048 && height > 0 && height <= 1200);
        const int left = x + client.x - bounds.left;
        const int top = y + client.y - bounds.top;
        require(left >= 0 && top >= 0 && left + width <= size.Width && top + height <= size.Height);
        auto access = frame.Surface().as<::Windows::Graphics::DirectX::Direct3D11::IDirect3DDxgiInterfaceAccess>();
        com_ptr<ID3D11Texture2D> texture;
        check_hresult(access->GetInterface(__uuidof(ID3D11Texture2D), texture.put_void()));
        D3D11_TEXTURE2D_DESC desc{};
        if (staging) staging->GetDesc(&desc);
        if (desc.Width != UINT(width) || desc.Height != UINT(height)) {
            desc.Width = UINT(width);
            desc.Height = UINT(height);
            desc.MipLevels = desc.ArraySize = desc.SampleDesc.Count = 1;
            desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
            desc.Usage = D3D11_USAGE_STAGING;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
            staging = nullptr;
            check_hresult(device->CreateTexture2D(&desc, nullptr, staging.put()));
        }
        const D3D11_BOX box{UINT(left), UINT(top), 0, UINT(left + width), UINT(top + height), 1};
        context->CopySubresourceRegion(staging.get(), 0, 0, 0, 0, texture.get(), 0, &box);
        D3D11_MAPPED_SUBRESOURCE mapped{};
        check_hresult(context->Map(staging.get(), 0, D3D11_MAP_READ, 0, &mapped));
        uint64_t value = 14695981039346656037ULL;
        for (int row = 0; row < height; ++row) {
            const auto pixels = static_cast<const uint8_t*>(mapped.pData) + row * mapped.RowPitch;
            for (int col = 0; col < width * 4; ++col) {
                value = (value ^ pixels[col]) * 1099511628211ULL;
            }
        }
        context->Unmap(staging.get(), 0);
        at = frame.SystemRelativeTime().count();
        digest = value;
        frame.Close();
        return S_OK;
    }
};

std::unique_ptr<Observer> current;
}

extern "C" __declspec(dllexport) HRESULT begin_chart(DWORD pid, int width, int height) noexcept {
    try {
        require(!current);
        current = std::make_unique<Observer>(pid, width, height);
        return S_OK;
    } catch (...) { return to_hresult(); }
}

extern "C" __declspec(dllexport) HRESULT read_chart(int x, int y, int width, int height,
        int64_t* at, uint64_t* digest) noexcept {
    try {
        require(current && at && digest);
        return current->next(x, y, width, height, *at, *digest);
    } catch (...) { return to_hresult(); }
}

extern "C" __declspec(dllexport) HRESULT end_chart() noexcept {
    try {
        require(bool(current));
        current->session.Close();
        current->pool.Close();
        current.reset();
        // The helper runs in an isolated worker. Release cached factory
        // interfaces before that worker tears down its WinRT apartment.
        clear_factory_cache();
        return S_OK;
    } catch (...) { return to_hresult(); }
}
