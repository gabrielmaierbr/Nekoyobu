//! Quanta memória há quando o programa falha. Diz se o que faltou foi a do computador ou a da placa.
#![allow(unsafe_code)]

use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO,
    IDXGIAdapter3, IDXGIFactory1,
};
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::core::Interface;

/// Tudo em MB. `None` se o sistema não disser.
pub fn memory() -> Option<String> {
    let mb = |bytes: u64| bytes >> 20;
    let size = |size: usize| u32::try_from(size).unwrap_or(0);
    let mut all =
        MEMORYSTATUSEX { dwLength: size(size_of::<MEMORYSTATUSEX>()), ..MEMORYSTATUSEX::default() };
    let mut mine = PROCESS_MEMORY_COUNTERS_EX::default();
    // SAFETY: as duas estruturas são nossas e dizem o próprio tamanho.
    unsafe {
        GlobalMemoryStatusEx(&raw mut all).ok()?;
        let cb = size(size_of::<PROCESS_MEMORY_COUNTERS_EX>());
        let counters = (&raw mut mine).cast::<PROCESS_MEMORY_COUNTERS>();
        GetProcessMemoryInfo(GetCurrentProcess(), counters, cb).ok()?;
    }
    let mut words = format!(
        "Memória: programa {} MB · RAM livre {} de {} MB · com a paginação, livre {} de {} MB",
        mb(mine.PrivateUsage as u64),
        mb(all.ullAvailPhys),
        mb(all.ullTotalPhys),
        mb(all.ullAvailPageFile),
        mb(all.ullTotalPageFile),
    );
    if let Some(board) = board() {
        words.push_str(&format!(
            "\nPlaca: programa {} MB · disponível para ele {} MB",
            mb(board.CurrentUsage),
            mb(board.Budget)
        ));
    }
    Some(words)
}

fn board() -> Option<DXGI_QUERY_VIDEO_MEMORY_INFO> {
    let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
    // SAFETY: cada interface é conferida, e `info` é nossa.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let adapter: IDXGIAdapter3 = factory.EnumAdapters1(0).ok()?.cast().ok()?;
        adapter.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &raw mut info).ok()?;
    }
    Some(info)
}

#[test]
fn it_knows_how_much_there_is() {
    let words = memory().unwrap();
    assert!(words.starts_with("Memória: programa ") && !words.contains("de 0 MB"), "{words}");
}
