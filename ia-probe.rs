use super::*;
use std::cell::Cell;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIFactory4};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R16_UINT, DXGI_FORMAT_R32_UINT, DXGI_SAMPLE_DESC};

thread_local! {
    pub(super) static EMISSIONS: Cell<[usize; 2]> = const { Cell::new([0, 0]) };
}

pub(super) fn emitted(slot: usize) {
    EMISSIONS.with(|c| {
        let mut value = c.get();
        value[slot] += 1;
        c.set(value);
    });
}

fn counts(label: &str, baseline: [usize; 2], proposed: [usize; 2]) {
    let got = EMISSIONS.with(|c| c.replace([0, 0]));
    println!("IA_MEASURE {label}: vertex={} index={}", got[0], got[1]);
    let expected = match std::env::var("IA_MEASURE_VARIANT").unwrap().as_str() {
        "parent" => baseline,
        "pr" => proposed,
        value => panic!("unexpected variant {value}"),
    };
    assert_eq!(got, expected, "{label}");
}

#[test]
fn recorded_ia_calls() {
    let size = std::mem::size_of::<State>();
    println!("IA_MEASURE State size={size} bytes align={}", std::mem::align_of::<State>());
    // Use an ordinary WARP direct command list and a live, correctly sized GPU buffer.
    let factory: IDXGIFactory4 = unsafe { CreateDXGIFactory1() }.unwrap();
    let adapter: IDXGIAdapter = unsafe { factory.EnumWarpAdapter() }.unwrap();
    let mut device: Option<ID3D12Device> = None;
    unsafe { D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device) }.unwrap();
    let device = device.unwrap();
    let allocator: ID3D12CommandAllocator = unsafe { device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT) }.unwrap();
    let raw: ID3D12GraphicsCommandList = unsafe { device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None) }.unwrap();
    let (mut list, mock_log) = crate::host::pix_test_support::mock_host_list();
    list.list7 = raw.cast().unwrap();
    list.list = raw;
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, CreationNodeMask: 1, VisibleNodeMask: 1, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER, Width: 65536, Height: 1, DepthOrArraySize: 1, MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR, ..Default::default()
    };
    let mut buffer: Option<ID3D12Resource> = None;
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_GENERIC_READ, None, &mut buffer) }.unwrap();
    let address = 0x4_0000_0000;
    let buffer = buffer.unwrap();
    assert_ne!(unsafe { buffer.GetGPUVirtualAddress() }, 0);
    crate::shadow::register_ia_probe_buffer(buffer, address, desc.Width);
    let mut state = State::default();
    let mut vb = VertexView { address, size: 256, stride: 16 };
    let mut ib = IndexView { address: address + 512, size: 256, format: DXGI_FORMAT_R16_UINT.0 as u32 };
    let bind = |s: &mut State, v, i| {
        s.set_vertex_buffers(0, &[v]);
        s.set_index_buffer(Some(&i));
    };
    bind(&mut state, vb, ib);
    assert!(state.input_buffers(&list, 1, true));
    counts("first indexed binding", [1, 1], [1, 1]);
    for _ in 0..64 {
        assert!(state.input_buffers(&list, 1, true));
    }
    counts("64 untouched inputs", [0, 0], [0, 0]);
    for _ in 0..64 {
        bind(&mut state, vb, ib);
        assert!(state.input_buffers(&list, 1, true));
    }
    counts("64 identical explicit rebinds", [64, 64], [0, 0]);
    crate::descriptor::stage::changed(address, address + 1024);
    assert!(state.input_buffers(&list, 1, true));
    counts("mapping generation changed, same GPU views", [1, 1], [0, 0]);
    vb.stride = 32;
    ib.format = DXGI_FORMAT_R32_UINT.0 as u32;
    bind(&mut state, vb, ib);
    assert!(state.input_buffers(&list, 1, true));
    counts("changed stride and index format", [1, 1], [1, 1]);
    unsafe { list.list.ClearState(None) };
    state.after_foreign(&list);
    assert!(state.input_buffers(&list, 1, true));
    counts("after foreign commands", [1, 1], [1, 1]);
    state.tables_done();
    assert!(state.input_buffers(&list, 1, true));
    counts("after tables_done", [1, 1], [1, 1]);
    unsafe {
        list.list.Close().unwrap();
        allocator.Reset().unwrap();
        list.list.Reset(&allocator, None).unwrap();
    }
    state.reset(std::ptr::null());
    bind(&mut state, vb, ib);
    assert!(state.input_buffers(&list, 1, true));
    counts("after command list reset", [1, 1], [1, 1]);
    for _ in 0..64 {
        bind(&mut state, vb, ib);
        assert!(state.input_buffers(&list, 0, false));
    }
    counts("64 no-slot nonindexed mesh-shaped inputs", [0, 0], [0, 0]);
    unsafe { list.list.Close() }.unwrap();
    crate::shadow::unregister(address as usize, address);
    mock_log.assert_no_failures();
}
