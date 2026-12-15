//! Upload memory in the card's own memory on NVIDIA's cards without a large
//! BAR: the window of video memory the CPU can write that every card has
//! (256 MB without Resizable BAR), reached through NVAPI
//! (`NvAPI_D3D12_CreateCommittedResource` with
//! `NV_D3D12_RESOURCE_FLAG_CPUVISIBLE_VIDMEM`, which applies to upload
//! resources only, and `NvAPI_D3D12_QueryCpuVisibleVidmem`, driver 465 on).
//!
//! The fed graphics heap (`crate::heapfeed`) is written in place where the
//! host has GPU upload heaps; without them its announced bytes go through
//! upload memory and the copy queue, 16 to 30 MB a frame in town. In the PC's
//! memory the copy reads them across the bus (a card on eight lanes of an
//! older bus spends milliseconds a frame on it); in this window it copies
//! card memory to card memory. The heap itself cannot live there: the card
//! writes parts of it (`crate::heapfeed` `cards_own`), and these resources
//! are upload resources, which the card only reads.
//!
//! The driver keeps its own things in the window: at most [`MOST`] bytes are
//! taken, and never the last [`LEAVE`] bytes free. Off unless
//! `YOTIKZ_VIDMEM_UPLOAD=1`.

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::core::Interface;

/// `NvAPI_D3D12_QueryCpuVisibleVidmem`'s and
/// `NvAPI_D3D12_CreateCommittedResource`'s numbers (`nvapi_interface.h`).
const QUERY_CPU_VISIBLE_VIDMEM: u32 = 0x2632_2BC3;
const CREATE_COMMITTED_RESOURCE: u32 = 0x027E_98AE;

/// `NV_D3D12_RESOURCE_FLAG_CPUVISIBLE_VIDMEM`.
const CPU_VISIBLE_VIDMEM: u32 = 2;

/// `NV_RESOURCE_PARAMS_V1`; its version is `MAKE_NVAPI_VERSION`: the size,
/// and the version number at bit 16.
#[repr(C)]
struct ResourceParams {
    version: u32,
    flags: u32,
}

/// The most bytes of the window taken.
const MOST: u64 = 96 << 20;
/// The window's bytes always left free, for the driver.
const LEAVE: u64 = 64 << 20;

/// Bytes taken so far.
static TAKEN: AtomicU64 = AtomicU64::new(0);

type QueryVidmem = unsafe extern "C" fn(*mut c_void, *mut u64, *mut u64) -> i32;
type CreateCommitted = unsafe extern "C" fn(
    *mut c_void,
    *const D3D12_HEAP_PROPERTIES,
    D3D12_HEAP_FLAGS,
    *const D3D12_RESOURCE_DESC,
    D3D12_RESOURCE_STATES,
    *const c_void,
    *const ResourceParams,
    *const windows::core::GUID,
    *mut *mut c_void,
    *mut bool,
) -> i32;

/// NVAPI's two functions, where the switch is on, the card is NVIDIA's, the
/// heap is fed through upload memory (no GPU upload heaps, or
/// `YOTIKZ_HEAP_DIRECT=0`) and the driver has both. Said once.
fn api() -> Option<(QueryVidmem, CreateCommitted)> {
    static API: OnceLock<Option<(QueryVidmem, CreateCommitted)>> = OnceLock::new();
    *API.get_or_init(|| {
        // Asked for only: on a card with Resizable BAR, copies from it measured as from the
        // PC's memory (0.61 against 0.73 ms a frame of waits for the copy queue, within the
        // runs' noise), and the window is the driver's too.
        if !std::env::var("YOTIKZ_VIDMEM_UPLOAD").is_ok_and(|v| v.trim() == "1") {
            return None;
        }
        let host = crate::host::host()?;
        // The heap written in place needs no upload memory.
        if crate::heapfeed::direct_wanted() && host.gpu_upload_heaps() {
            return None;
        }
        let query = crate::reflex::interface().ok()?;
        // SAFETY: NVAPI's export, asked for functions by number.
        let (q, c) = unsafe { (query(QUERY_CPU_VISIBLE_VIDMEM), query(CREATE_COMMITTED_RESOURCE)) };
        if q.is_null() || c.is_null() {
            tracing::info!("upload memory: the driver has no CPU-visible video memory functions (NVAPI, driver 465 on)");
            return None;
        }
        // SAFETY: NVAPI's functions of those numbers, with their signatures
        // from `nvapi.h`.
        let api = unsafe {
            (std::mem::transmute::<*mut c_void, QueryVidmem>(q), std::mem::transmute::<*mut c_void, CreateCommitted>(c))
        };
        let (mut total, mut free) = (0u64, 0u64);
        // SAFETY: a live device and two outputs.
        let status = unsafe { (api.0)(host.device.as_raw(), &mut total, &mut free) };
        tracing::info!(
            status,
            total_mb = total >> 20,
            free_mb = free >> 20,
            "upload memory: the fed heap's in the card's memory the CPU writes (NVIDIA's CPU-visible video memory, no \
             Resizable BAR), up to {} MB, {} MB left to the driver (YOTIKZ_VIDMEM_UPLOAD=1)",
            MOST >> 20,
            LEAVE >> 20
        );
        (status == 0 && total > 0).then_some(api)
    })
}

/// An upload buffer of `size` bytes in the window, mapped for writing;
/// `None` where the window has no room for it (the caller takes the PC's
/// memory then).
pub(crate) fn upload_arena(size: u64) -> Option<(ID3D12Resource, *mut u8)> {
    let (query, create) = api()?;
    let host = crate::host::host()?;
    if TAKEN.load(Relaxed) + size > MOST {
        return None;
    }
    let (mut total, mut free) = (0u64, 0u64);
    // SAFETY: a live device and two outputs.
    if unsafe { query(host.device.as_raw(), &mut total, &mut free) } != 0 || free < size + LEAVE {
        return None;
    }
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let params = ResourceParams { version: size_of::<ResourceParams>() as u32 | (1 << 16), flags: CPU_VISIBLE_VIDMEM };
    let mut made: *mut c_void = std::ptr::null_mut();
    // SAFETY: live descriptions for the call, the resource interface's id
    // and an output for it.
    let status = unsafe {
        create(
            host.device.as_raw(),
            &heap,
            D3D12_HEAP_FLAG_NONE,
            &desc,
            D3D12_RESOURCE_STATE_GENERIC_READ,
            std::ptr::null(),
            &params,
            &ID3D12Resource::IID,
            &mut made,
            std::ptr::null_mut(),
        )
    };
    if status != 0 || made.is_null() {
        return None;
    }
    // SAFETY: an ID3D12Resource NVAPI made for us, whose reference we own.
    let buffer = unsafe { ID3D12Resource::from_raw(made) };
    let mut data = std::ptr::null_mut();
    // SAFETY: a live upload buffer, mapped whole.
    unsafe { buffer.Map(0, None, Some(&mut data)) }.ok()?;
    TAKEN.fetch_add(size, Relaxed);
    Some((buffer, data.cast()))
}
