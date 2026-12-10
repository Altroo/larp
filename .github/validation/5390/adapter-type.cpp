// Read-only comparison for larpcity/larp#5390. Build from an x64 VS developer prompt:
// cl /nologo /EHsc /W4 /std:c++17 adapter-type.cpp dxgi.lib gdi32.lib
#include <windows.h>
#include <d3dkmthk.h>
#include <dxgi1_6.h>
#include <wrl/client.h>

#include <cstdio>
#include <vector>

using Microsoft::WRL::ComPtr;

static void print_type(LUID luid) {
    D3DKMT_OPENADAPTERFROMLUID open{};
    open.AdapterLuid = luid;
    NTSTATUS status = D3DKMTOpenAdapterFromLuid(&open);
    if (status < 0) {
        std::printf(" open-status=0x%08lx\n", static_cast<unsigned long>(status));
        return;
    }
    D3DKMT_ADAPTERTYPE type{};
    D3DKMT_QUERYADAPTERINFO query{};
    query.hAdapter = open.hAdapter;
    query.Type = KMTQAITYPE_ADAPTERTYPE;
    query.pPrivateDriverData = &type;
    query.PrivateDriverDataSize = sizeof(type);
    status = D3DKMTQueryAdapterInfo(&query);
    D3DKMT_CLOSEADAPTER close{};
    close.hAdapter = open.hAdapter;
    D3DKMTCloseAdapter(&close);
    if (status < 0) {
        std::printf(" type-status=0x%08lx\n", static_cast<unsigned long>(status));
        return;
    }
    std::printf(" type=0x%08x indirect=%u hybrid-discrete=%u render=%u display=%u\n",
                type.Value, static_cast<unsigned>(type.IndirectDisplayDevice),
                static_cast<unsigned>(type.HybridDiscrete), static_cast<unsigned>(type.RenderSupported),
                static_cast<unsigned>(type.DisplaySupported));
}

int main() {
    ComPtr<IDXGIFactory6> factory;
    HRESULT hr = CreateDXGIFactory1(IID_PPV_ARGS(&factory));
    if (FAILED(hr)) {
        std::fprintf(stderr, "DXGI factory failed (0x%08lx)\n", static_cast<unsigned long>(hr));
        return 1;
    }
    std::vector<LUID> preferred;
    for (UINT rank = 0; ; ++rank) {
        ComPtr<IDXGIAdapter1> adapter;
        hr = factory->EnumAdapterByGpuPreference(rank, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
                                                  IID_PPV_ARGS(&adapter));
        if (hr == DXGI_ERROR_NOT_FOUND) break;
        DXGI_ADAPTER_DESC1 desc{};
        if (FAILED(hr) || FAILED(adapter->GetDesc1(&desc))) {
            std::fputs("Could not read the high-performance adapter list.\n", stderr);
            return 1;
        }
        preferred.push_back(desc.AdapterLuid);
    }
    for (UINT index = 0; ; ++index) {
        ComPtr<IDXGIAdapter1> adapter;
        hr = factory->EnumAdapters1(index, &adapter);
        if (hr == DXGI_ERROR_NOT_FOUND) return index == 0 ? 1 : 0;
        DXGI_ADAPTER_DESC1 desc{};
        if (FAILED(hr) || FAILED(adapter->GetDesc1(&desc))) {
            std::fputs("Could not read the DXGI adapter list.\n", stderr);
            return 1;
        }
        std::printf("dxgi-index=%u high-performance-rank=", index);
        size_t rank = 0;
        while (rank < preferred.size() && (preferred[rank].LowPart != desc.AdapterLuid.LowPart ||
                                           preferred[rank].HighPart != desc.AdapterLuid.HighPart)) ++rank;
        if (rank == preferred.size()) std::printf("unknown");
        else std::printf("%zu", rank);
        std::printf(" luid(high:low)=%08lx:%08lx pci=%04x:%04x",
                    static_cast<unsigned long>(desc.AdapterLuid.HighPart), desc.AdapterLuid.LowPart,
                    desc.VendorId, desc.DeviceId);
        for (UINT outputIndex = 0; ; ++outputIndex) {
            ComPtr<IDXGIOutput> output;
            hr = adapter->EnumOutputs(outputIndex, &output);
            if (hr == DXGI_ERROR_NOT_FOUND) { std::printf(" outputs=%u", outputIndex); break; }
            if (FAILED(hr)) { std::printf(" outputs-status=0x%08lx", static_cast<unsigned long>(hr)); break; }
        }
        print_type(desc.AdapterLuid);
    }
}
