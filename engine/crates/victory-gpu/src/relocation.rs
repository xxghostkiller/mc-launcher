//! GPU-side classification of a fully free defragmentation heap. Only direct
//! single-group dispatches of one audited guest program can use this path.
//! The normal guest PSO (and all its original bindings) runs for every miss.
use std::sync::{OnceLock, atomic::{AtomicU64, Ordering}};
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{GUID, Interface};
use crate::{descriptor::View, host::{self, HostList}, pipeline::host::HostPipeline};
#[path = "relocation_layout.rs"]
pub(crate) mod layout;
#[path = "relocation_audit.rs"]
pub(crate) mod audit;
use audit::Event;

pub(crate) const GUEST_HASH: [u8; 32] = [
    0x02,0x38,0x4a,0x60,0xfd,0xa6,0xf2,0xd0,0x05,0x5f,0x36,0xf7,0xa6,0xb1,0x40,0xcb,
    0x0f,0x3d,0xd6,0x36,0xed,0x67,0x97,0xbb,0x44,0xbc,0x2a,0xc7,0xce,0x5a,0x2d,0x7a,
];

pub(crate) fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| crate::switch::on("VICTORY_MAX_RELOCATION"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PartialMode {
    Off,
    Act,
    Observe,
}

pub(crate) fn partial_mode() -> PartialMode {
    static MODE: OnceLock<PartialMode> = OnceLock::new();
    *MODE.get_or_init(|| match std::env::var("VICTORY_MAX_V5_PARTIAL_RELOCATION").as_deref() {
        Ok("1") => PartialMode::Act,
        Ok("observe") => PartialMode::Observe,
        _ => PartialMode::Off,
    })
}

pub(crate) fn structured_moves() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| enabled() && crate::switch::on("VICTORY_MAX_V4_STRUCTURED_MOVE_LIST"))
}

/// Only the exact live move-list output. Counter-bearing and placed views
/// take the original path. Padding in the final word is unspecified.
pub(crate) fn is_move_list(view: &View) -> bool {
    matches!(view, View::Unordered(_,0,Some(w)) if w[..9]==[0,1,0,0,128,8,0,0,0])
}

/// A certificate for the main D3D12 UAV actually written to a new list-owned
/// slot. It is usable only by that recording, heap, slot and guest record.
#[derive(Clone,Copy,Debug)]
pub(crate) struct MoveList {
    pub recording: u64, pub heap: u64, pub slot: u32, pub record: [u32;3],
    pub guest: u64, pub resource: usize, pub offset: u64,
}

impl MoveList {
    pub fn retained(&self, recording:u64, heap:&crate::descriptor::host::HostHeap, slot:u32) -> bool {
        self.recording==recording && self.slot==slot && self.heap==heap.id() &&
            heap.kept_in(slot).is_some_and(|r| {
                // SAFETY: kept_in holds a strong reference. Width is in bytes for this buffer.
                r.as_raw() as usize==self.resource && self.offset.checked_add(1024)
                    .is_some_and(|end| end<=unsafe{r.GetDesc()}.Width)
            })
    }
}

/// Host allocation padding may exceed the guest resource. Require all
/// 1,024 output bytes to fit both logical extents, plus the actual D3D
/// resource, at exactly the offset produced by structured-to-raw conversion.
pub(crate) fn move_window(guest: u64, object_len:u64, span:(u64,u64),
    offset:u64, raw_first:u64, raw_count:u32, width:u64) -> bool {
    guest != 0 && object_len >= 1024 && guest.checked_add(1024).is_some()
        && guest.checked_sub(span.0).and_then(|o| o.checked_add(1024)).is_some_and(|end| end<=span.1)
        && offset.is_multiple_of(16) && raw_first.checked_mul(4)==Some(offset)
        && raw_count==256 && offset.checked_add(1024).is_some_and(|end|end<=width)
}

// An internal D3D object tag, attached only at known committed allocations.
// Two different committed resources cannot alias each other's heap storage.
const COMMITTED: GUID = GUID::from_u128(0x294b4aea_c0ca_41e0_ba2a_e20b7b721321);

pub(crate) fn mark_committed(buffer: &ID3D12Resource) {
    if enabled() {
        let byte = 1u8;
        // SAFETY: D3D copies the byte into this COM object's private data.
        let _ = unsafe {buffer.SetPrivateData(&COMMITTED, 1, Some((&raw const byte).cast()))};
    }
}

pub(crate) fn committed_table(heap: &crate::descriptor::host::HostHeap, slot: u32) -> Result<(), Event> {
    let mut ids = [0usize;4];
    for (i, id) in ids.iter_mut().enumerate() {
        let res = heap.kept_in(slot + i as u32).ok_or(Event::MissingHeldResource)?;
        let mut size = 1;
        let mut byte = 0u8;
        // SAFETY: the live resource owns the queried property.
        if unsafe {res.GetPrivateData(&COMMITTED, &mut size, Some((&raw mut byte).cast()))}.is_err()
            || size != 1 || byte != 1 { return Err(Event::UnprovenBacking); }
        *id = res.as_raw() as usize;
    }
    layout::distinct(&ids).then_some(()).ok_or(Event::HostAlias)
}

// All guest views fit, have the expected kinds and are pairwise disjoint.
// Keep the test in GPU-address space, never mapping heap data onto the CPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewRefusal {
    MissingOrStale, ExpectedConstant, ExpectedUav, CounterResource, ImplicitView,
    PlacedTexture, WrongDimension, Structured, WrongFormat, RawFlags,
}

fn raw_refusal(format: u32, words: &[u32]) -> ViewRefusal {
    if words[1] != 1 { ViewRefusal::WrongDimension }
    else if words[5] != 0 { ViewRefusal::Structured }
    else if format != 39 { ViewRefusal::WrongFormat }
    else { ViewRefusal::RawFlags }
}

fn first_view_refusal(seen: &AtomicU64, reason: ViewRefusal) -> bool {
    let bit = 1u64 << reason as u32;
    seen.load(Ordering::Relaxed) & bit == 0 && seen.fetch_or(bit, Ordering::Relaxed) & bit == 0
}

/// Report the first occurrence per slot and refusal from the same guest
/// view snapshot that failed validation. Never inspect subsequent slots or
/// read guest buffer contents merely to diagnose an invalid binding.
fn refused(slot: usize, reason: ViewRefusal, view: Option<&View>) -> Event {
    static SEEN: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
    if audit::enabled() && first_view_refusal(&SEEN[slot], reason) {
        let (kind, counter, resource_dimension, words): (_, _, _, Option<&[u32]>) = match view {
            None => ("unresolved",false,None,None),
            Some(View::Constant(..)) => ("cbv",false,None,None),
            Some(View::Shader(_,w)) => ("srv",false,None,w.as_ref().map(|w| &w[..])),
            Some(View::Unordered(_,c,w)) => ("uav",*c != 0,None,w.as_ref().map(|w| &w[..])),
            Some(View::Placed(u,resource,w)) => (if *u {"placed-uav"} else {"placed-srv"},false,Some(resource[0]),Some(&w[..10])),
            Some(View::Sampler(_) | View::ConsoleSampler(_)) => ("sampler",false,None,None),
        };
        // Field offsets below are the D3D12_BUFFER_UAV layout. Only
        // interpret them for a UAV whose dimension is actually BUFFER.
        let uav = matches!(view, Some(View::Unordered(..) | View::Placed(true,..)));
        let buffer = words.filter(|w| uav && w[1] == 1);
        tracing::info!(target:"victory_v3", shader="02384a60fda6f2d0", slot, reason=?reason,
            kind, counter, resource_dimension, format=words.map(|w| crate::resource::pc_format(w[0])),
            dimension=words.map(|w| w[1]), first=buffer.map(|w| u64::from(w[2]) | (u64::from(w[3])<<32)),
            elements=buffer.map(|w| w[4]), stride=buffer.map(|w| w[5]), flags=buffer.map(|w| w[8]),
            "Maximum V4 relocation guest binding refused");
    }
    Event::GuestViewKind
}

pub(crate) fn valid_views(table: u64, move_list: Option<&MoveList>) -> Result<bool, Event> {
    fn ranges(table: u64, move_list: Option<&MoveList>) -> Result<([(u64,u64);4],bool), Event> {
        let mut result = [(0,0);4];
        let mut structured=false;
        for (i, (begin,end)) in result.iter_mut().enumerate() {
            let addr = table.checked_add(i as u64 * 32).ok_or(Event::GuestRange)?;
            let record = crate::descriptor::record_at(addr).ok_or_else(|| refused(i,ViewRefusal::MissingOrStale,None))?;
            let view = crate::descriptor::view_at(record[1],record[2]).ok_or_else(|| refused(i,ViewRefusal::MissingOrStale,None))?;
            let (address, length) = if i == 3 {
                let View::Constant(address, size) = view else { return Err(refused(i,ViewRefusal::ExpectedConstant,Some(&view))) };
                (address, u64::from(size))
            } else {
                let words: &[u32] = match &view {
                    View::Unordered(_, 0, Some(words)) => words,
                    View::Placed(true, res, words) if res[0] == 1 => words,
                    _ => {
                        let why = match &view {
                            View::Unordered(_,counter,_) if *counter != 0 => ViewRefusal::CounterResource,
                            View::Unordered(_,_,None) => ViewRefusal::ImplicitView,
                            View::Placed(true,..) => ViewRefusal::PlacedTexture,
                            _ => ViewRefusal::ExpectedUav,
                        };
                        return Err(refused(i,why,Some(&view)));
                    }
                };
                // R32_TYPELESS, BUFFER, no structure stride, raw UAV flag.
                let format = crate::resource::pc_format(words[0]);
                let proved = i==2 && is_move_list(&view) && move_list.is_some_and(|p|p.record==record
                    && crate::descriptor::host::buffer_range(&view)==Some((p.guest,1024)));
                structured |= proved;
                if !layout::raw(format, words) && !proved {
                    return Err(refused(i,raw_refusal(format,words),Some(&view)));
                }
                crate::descriptor::host::buffer_range(&view).ok_or(Event::GuestRange)?
            };
            if address == 0 || !layout::fits(i,length) { return Err(Event::GuestRange); }
            (*begin,*end) = (address,address.checked_add(length).ok_or(Event::GuestRange)?);
        }
        Ok((result,structured))
    }
    let (r,structured) = ranges(table,move_list)?;
    disjoint(&r).then_some(structured).ok_or(Event::GuestAlias)
}

pub(crate) fn structured_event(recorded:bool) {
    static COUNTS:[AtomicU64;2]=[const{AtomicU64::new(0)};2];
    let n=COUNTS[usize::from(recorded)].fetch_add(1,Ordering::Relaxed)+1;
    if n==1 || n.is_multiple_of(256) {
        let stage=if recorded {"classifier-recorded"} else {"producer-witness-accepted"};
        tracing::info!(target:"victory_v3",stage,count=n,"Maximum V4 structured relocation recording counters");
    }
}

fn disjoint(ranges: &[(u64,u64)]) -> bool {
    ranges.iter().enumerate().all(|(i,&(a,b))|
        ranges[..i].iter().all(|&(c,d)| b <= c || d <= a))
}

pub(crate) struct Kernel { root: ID3D12RootSignature, pso: ID3D12PipelineState }

pub(crate) fn kernel(host: &host::Host) -> Option<&Kernel> {
    let device = &host.device;
    host.relocation.get_or_init(|| {
        let build = || -> windows::core::Result<Kernel> {
            let mode = partial_mode();
            let source = match mode {
                PartialMode::Off => include_str!("relocation.hlsl"),
                PartialMode::Act => include_str!("relocation_partial.hlsl"),
                PartialMode::Observe => concat!("#define OBSERVE_ONLY 1\n", include_str!("relocation_partial.hlsl")),
            };
            let code = host::compile(source, windows::core::s!("main"), windows::core::s!("cs_5_1"))?;
            // SAFETY: the compiled blob contains the matching root signature.
            unsafe {
                let root: ID3D12RootSignature = device.CreateRootSignature(0, &code)?;
                let pso = device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                    ..Default::default()
                })?;
                if mode != PartialMode::Off {
                    tracing::info!(target:"victory_v3", ?mode, "Maximum V5 partial relocation classifier ready");
                }
                Ok(Kernel { root, pso })
            }
        };
        build().inspect_err(|e| tracing::warn!(target:"victory_v3", %e, "relocation classifier unavailable; keeping direct dispatch")).ok()
    }).as_ref()
}

pub(crate) fn record(
    list: &HostList, guest: &HostPipeline, (param, words): (u32, &[u32]),
    [heap, cb]: [D3D12_GPU_DESCRIPTOR_HANDLE; 2], sig: &ID3D12CommandSignature,
) -> Result<(), Event> {
    let pass = kernel(host::host().ok_or(Event::NoKernel)?).ok_or(Event::NoKernel)?;
    // Dispatch dimensions are always three genuine DWORDs. The optional
    // classifier writes its decision code to a separate private DWORD.
    let bytes = if partial_mode() == PartialMode::Off { 12 } else { 16 };
    let scratch = list.indirect_scratch(bytes).ok_or(Event::NoScratch)?;
    let initial = list.indirect_state(&scratch);
    let l = &list.list;
    // All fallible preparation is complete. Scratch is private to the list,
    // retained by the existing indirect allocator, and returned to COMMON by
    // the existing list-close path. The guest resources are held by bind.
    unsafe {
        l.ResourceBarrier(&[host::transition(&scratch, initial, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
        l.SetComputeRootSignature(&pass.root);
        l.SetPipelineState(&pass.pso);
        l.SetComputeRootDescriptorTable(0, heap);
        l.SetComputeRootDescriptorTable(1, cb);
        l.SetComputeRootUnorderedAccessView(2,scratch.GetGPUVirtualAddress());
        l.Dispatch(1,1,1);
        // Also order writes to guest arguments/heap for their consumers. On a
        // miss the classifier has read the heap but made no guest writes.
        l.ResourceBarrier(&[
            D3D12_RESOURCE_BARRIER {Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default()},
            host::transition(&scratch,D3D12_RESOURCE_STATE_UNORDERED_ACCESS,D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT),
        ]);
        l.SetComputeRootSignature(&guest.root);
        l.SetPipelineState(&guest.pso);
        l.SetComputeRoot32BitConstants(param, words.len() as u32, words.as_ptr().cast(), 0);
        // This conditional call replaces the ordinary guest Dispatch. Keep the
        // classifier, ordering barriers and result readback outside its timer.
        // A zero-X decision can still retire a short ExecuteIndirect sample.
        list.gpu_operation("relocation-indirect", || (guest.pso.as_raw() as usize, guest.name.clone()),
            || l.ExecuteIndirect(sig,1,&scratch,0,None,0));
    }
    list.sample_relocation_result(&scratch);
    list.indirect_readable(&scratch);
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let n = COUNT.fetch_add(1, Ordering::Relaxed) + 1;
    if n == 1 || n % 512 == 0 {
        tracing::info!(target:"victory_v3", count=n, "recorded relocation classifier and conditional original dispatch");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relocation_move_window_refuses_padding_and_misaligned_views() {
        let valid=|bytes,span,offset,first,count,width| move_window(0x1010,bytes,(0x1000,span),offset,first,count,width);
        assert!(valid(1024,1040,16,4,256,1040));
        assert!(!valid(1023,1040,16,4,256,65536));
        assert!(!valid(1024,1039,16,4,256,65536));
        assert!(!valid(1024,1040,16,4,256,1039));
        assert!(!valid(1024,1040,8,2,256,65536));
        assert!(!valid(1024,1040,16,0,256,65536));
        assert!(!valid(1024,1040,16,u64::MAX,256,65536));
        assert!(!valid(1024,1040,16,4,255,65536));
    }
    #[test]
    fn relocation_view_audit_preserves_strict_raw_checks_and_reports_distinct_failures_once() {
        let mut words = [0;10];
        words[1] = 1; words[4] = 128; words[5] = 16;
        assert!(!layout::raw(0,&words));
        assert_eq!(raw_refusal(0,&words),ViewRefusal::Structured);
        let a = AtomicU64::new(0);
        assert!(first_view_refusal(&a,ViewRefusal::Structured));
        assert!(!first_view_refusal(&a,ViewRefusal::Structured));
        words[5] = 0;
        assert_eq!(raw_refusal(0,&words),ViewRefusal::WrongFormat);
        assert!(first_view_refusal(&a,ViewRefusal::WrongFormat));
        assert_eq!(raw_refusal(39,&words),ViewRefusal::RawFlags);
        words[8] = 1;
        assert!(layout::raw(39,&words));
    }
    #[test]
    fn reject_aliases_but_allow_adjacent_views() {
        assert!(disjoint(&[(100,500),(500,1000),(50,100),(1200,1212)]));
        assert!(!disjoint(&[(100,500),(499,1000)]));
        assert!(!disjoint(&[(1000,2000),(1200,1300)]));
    }

    #[test]
    fn refuse_clamped_tables_structured_views_and_short_buffers() {
        assert_eq!(layout::table_slot(703003 * 32, 1000000, 999999), Some(703003));
        assert_eq!(layout::table_slot(5, 1000000, 999999), None);
        assert_eq!(layout::table_slot(31*32, 34, 999999), None);
        assert_eq!(layout::table_slot(31*32, 1000000, 34), None);
        let mut words = [39,1,0,0,358656,0,0,0,1,0];
        assert!(layout::raw(39, &words)); words[5] = 4;
        assert!(!layout::raw(39,&words)); assert!(!layout::raw(0,&[]));
        assert!(!layout::fits(1,8)); assert!(!layout::fits(3,32));
        assert!(!layout::distinct(&[1,2,3,1]));
    }
}
