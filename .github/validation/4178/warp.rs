
#[cfg(test)]
mod snapshot_resource_check {
    use super::{Picked, Picks};
    use std::sync::Arc;
    use windows::core::Interface;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIFactory4};
    use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;

    // Fork-only validation. Run this test alone, before any other device is created.
    #[test]
    fn invalidate_spans_with_a_warp_buffer() {
        unsafe {
            let mut debug: Option<ID3D12Debug> = None;
            if D3D12GetDebugInterface(&mut debug).is_ok() {
                debug.as_ref().unwrap().EnableDebugLayer();
            }
            let factory: IDXGIFactory4 = CreateDXGIFactory1().unwrap();
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().unwrap();
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).unwrap();
            let device = device.unwrap();
            let queue: Option<ID3D12InfoQueue> = debug.as_ref().map(|_| device.cast().unwrap());
            if let Some(q) = &queue { q.ClearStoredMessages(); }
            let heap = D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_UPLOAD,
                CreationNodeMask: 1, VisibleNodeMask: 1,
                ..Default::default()
            };
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER, Width: 65536, Height: 1, DepthOrArraySize: 1,
                MipLevels: 1, SampleDesc: DXGI_SAMPLE_DESC {Count: 1, Quality: 0},
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR, ..Default::default()
            };
            let mut resource: Option<ID3D12Resource> = None;
            device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc,
                D3D12_RESOURCE_STATE_GENERIC_READ, None, &mut resource).unwrap();
            let mut picks = Picks::default();
            let buffer = Arc::new(resource.unwrap());
            let observed = Arc::downgrade(&buffer);
            picks.update(0, Some(Picked {copy: Some((buffer, 0, 65536)), watch: (0,65536), entry: None}));
            let reader = picks.published_spans();
            picks.update(0, None);
            assert_eq!(reader[0].0.GetDesc().Width, 65536);
            drop(reader);
            assert!(observed.upgrade().is_none());
            assert!(picks.published_spans().is_empty());
            assert!(device.GetDeviceRemovedReason().is_ok());
            if let Some(q) = &queue { assert_eq!(q.GetNumStoredMessages(), 0); }
            println!("WARP buffer retirement passed; D3D12 debug layer enabled = {}", queue.is_some());
        }
    }
}
