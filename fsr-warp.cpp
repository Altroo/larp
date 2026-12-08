#include <windows.h>
#include <d3d12.h>
#include <d3d12sdklayers.h>
#include <dxgi1_6.h>
#include <wrl/client.h>
#include <array>
#include <fstream>
#include <iostream>
#include <stdexcept>
#include <vector>
using Microsoft::WRL::ComPtr;
extern "C" { __declspec(dllexport) extern const UINT D3D12SDKVersion = 620;
__declspec(dllexport) extern const char* D3D12SDKPath = ".\\D3D12\\"; }

void check(HRESULT hr, const char *operation) {
    if (FAILED(hr)) { std::cerr << operation << " HRESULT 0x" << std::hex << unsigned(hr) << std::endl; throw std::runtime_error(operation); }
}
D3D12_BARRIER_LAYOUT layout(UINT state) {
    switch(state) {
      case 0x4: return D3D12_BARRIER_LAYOUT_RENDER_TARGET;
      case 0x8: return D3D12_BARRIER_LAYOUT_UNORDERED_ACCESS;
      case 0x40: return D3D12_BARRIER_LAYOUT_GENERIC_READ;
      default: throw std::runtime_error("unexpected source trace state");
    }
}
int main() try {
    std::ifstream trace("fsr-barriers.txt");
    if (!trace) throw std::runtime_error("trace missing");
    ComPtr<ID3D12Debug> debug;
    check(D3D12GetDebugInterface(IID_PPV_ARGS(&debug)), "debug layer");
    debug->EnableDebugLayer();
    ComPtr<IDXGIFactory4> factory; check(CreateDXGIFactory1(IID_PPV_ARGS(&factory)), "DXGI");
    ComPtr<IDXGIAdapter> warp; check(factory->EnumWarpAdapter(IID_PPV_ARGS(&warp)), "WARP");
    ComPtr<ID3D12Device16> dev; check(D3D12CreateDevice(warp.Get(), D3D_FEATURE_LEVEL_12_0, IID_PPV_ARGS(&dev)), "WARP D3D12");
    D3D12_FEATURE_DATA_D3D12_OPTIONS12 opt{};
    check(dev->CheckFeatureSupport1(D3D12_FEATURE_D3D12_OPTIONS12,&opt,sizeof(opt),D3D12SDKVersion), "enhanced barrier support");
    if (!opt.EnhancedBarriersSupported) throw std::runtime_error("WARP lacks enhanced barriers");
    ComPtr<ID3D12InfoQueue> info; check(dev.As(&info),"debug info queue");
    ComPtr<ID3D12CommandQueue> queue; D3D12_COMMAND_QUEUE_DESC q{}; q.Type=D3D12_COMMAND_LIST_TYPE_DIRECT;
    check(dev->CreateCommandQueue(&q,IID_PPV_ARGS(&queue)),"queue");
    std::array<ComPtr<ID3D12Resource>,7> textures;
    D3D12_HEAP_PROPERTIES heap{};heap.Type=D3D12_HEAP_TYPE_DEFAULT;heap.CreationNodeMask=heap.VisibleNodeMask=1;
    D3D12_RESOURCE_DESC1 tex{};tex.Dimension=D3D12_RESOURCE_DIMENSION_TEXTURE2D;tex.Width=tex.Height=16;
    tex.DepthOrArraySize=tex.MipLevels=1;tex.Format=DXGI_FORMAT_R8G8B8A8_UNORM;tex.SampleDesc.Count=1;
    tex.Flags=D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET|D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
    D3D12_CLEAR_VALUE clear{};clear.Format=tex.Format;clear.Color[3]=1.0f;
    for(auto& t:textures)check(dev->CreateCommittedResource3(&heap,D3D12_HEAP_FLAG_NONE,&tex,D3D12_BARRIER_LAYOUT_RENDER_TARGET,&clear,nullptr,0,nullptr,IID_PPV_ARGS(&t)), "test texture");
    ComPtr<ID3D12CommandAllocator> alloc;check(dev->CreateCommandAllocator(q.Type,IID_PPV_ARGS(&alloc)),"allocator");
    ComPtr<ID3D12GraphicsCommandList7> list;
    check(dev->CreateCommandList(0,q.Type,alloc.Get(),nullptr,IID_PPV_ARGS(&list)),"command list");
    ComPtr<ID3D12DescriptorHeap> rtv;D3D12_DESCRIPTOR_HEAP_DESC hd{};hd.Type=D3D12_DESCRIPTOR_HEAP_TYPE_RTV;hd.NumDescriptors=1;
    check(dev->CreateDescriptorHeap(&hd,IID_PPV_ARGS(&rtv)),"RTV heap");
    auto target=rtv->GetCPUDescriptorHandleForHeapStart();
    dev->CreateRenderTargetView(textures[0].Get(),nullptr,target);
    list->ClearRenderTargetView(target,clear.Color,0,nullptr);
    unsigned count=0,slot=0,from=0,to=0;
    while(trace>>slot>>from>>to) {
        if(slot>=textures.size())throw std::runtime_error("invalid slot");
        D3D12_TEXTURE_BARRIER t{};
        t.SyncBefore=t.SyncAfter=D3D12_BARRIER_SYNC_ALL;t.AccessBefore=t.AccessAfter=D3D12_BARRIER_ACCESS_COMMON;
        t.LayoutBefore=layout(from);t.LayoutAfter=layout(to);t.pResource=textures[slot].Get();
        t.Subresources.IndexOrFirstMipLevel=D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;
        D3D12_BARRIER_GROUP g{};g.Type=D3D12_BARRIER_TYPE_TEXTURE;g.NumBarriers=1;g.pTextureBarriers=&t;
        list->Barrier(1,&g);++count;
    }
    if (!trace.eof()||count!=28)throw std::runtime_error("unexpected trace length");
    check(list->Close(),"close list");
    ID3D12CommandList *lists[]={list.Get()};queue->ExecuteCommandLists(1,lists);
    ComPtr<ID3D12Fence> fence;check(dev->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(&fence)),"fence");
    check(queue->Signal(fence.Get(),1),"fence signal");
    HANDLE event=CreateEvent(nullptr,FALSE,FALSE,nullptr);if(!event)throw std::runtime_error("no fence event");
    check(fence->SetEventOnCompletion(1,event),"fence completion");const auto waited=WaitForSingleObject(event,30000);CloseHandle(event);if(waited!=WAIT_OBJECT_0)throw std::runtime_error("fence timed out");
    check(dev->GetDeviceRemovedReason(),"device status");
    unsigned errors=0,warnings=0;
    for(UINT64 i=0;i<info->GetNumStoredMessagesAllowedByRetrievalFilter();i++){
        SIZE_T bytes=0;check(info->GetMessage(i,nullptr,&bytes),"message length");std::vector<unsigned char> buf(bytes);
        auto *m=reinterpret_cast<D3D12_MESSAGE*>(buf.data());check(info->GetMessage(i,m,&bytes),"message");
        if(m->Severity<=D3D12_MESSAGE_SEVERITY_WARNING){std::cerr<<m->pDescription<<std::endl;
            if(m->Severity==D3D12_MESSAGE_SEVERITY_WARNING)++warnings;else ++errors;}
    }
    std::cout<<"WARP + D3D12 Debug Layer: "<<count<<" enhanced texture barriers executed, "<<errors<<" errors, "<<warnings<<" warnings."<<std::endl;
    return errors!=0||warnings!=0;
} catch(const std::exception& e){std::cerr<<e.what()<<std::endl;return 1;}
