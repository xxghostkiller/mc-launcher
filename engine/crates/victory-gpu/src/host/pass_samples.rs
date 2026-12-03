//! Sparse direct-queue command timings. An interval straddles exactly one
//! recorded D3D12 work command. Its elapsed time can include dependencies.
//! No waits, command markers, additional submissions, or per-draw strings.
use super::{Host, HostList};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Graphics::Direct3D12::*;

const PAGES: usize = 64;
const PAIRS: usize = 16;
const KEYS: usize = 1024;
const PERIOD: u64 = 128;

pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_MAX_V4_GPU_SAMPLE"))
}

static THREADS: AtomicU64 = AtomicU64::new(0);
#[repr(usize)]
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Omission {
    RingFull,
    ListFull,
    AfterResolve,
    Reexecuted,
    Inflight,
    Unsubmitted,
    Unresolved,
    ZeroTimestamp,
    ReversedTimestamp,
    KeyLimit,
    DeviceRemoved,
    Unavailable,
}

const REASONS: usize = Omission::Unavailable as usize + 1;
static OMITTED: [AtomicU64; REASONS] = [const { AtomicU64::new(0) }; REASONS];

impl Omission {
    fn record(self, count: u64) {
        OMITTED[self as usize].fetch_add(count, Relaxed);
    }
}

fn list_omission(resolved: bool, pairs: usize) -> Option<Omission> {
    if resolved {
        Some(Omission::AfterResolve)
    } else if pairs >= PAIRS {
        Some(Omission::ListFull)
    } else {
        None
    }
}

fn retirement_omission(rec: &Recording, done: u64) -> Option<Omission> {
    if done == u64::MAX {
        Some(Omission::DeviceRemoved)
    } else if rec.runs > 1 {
        Some(Omission::Reexecuted)
    } else if !rec.resolved {
        Some(Omission::Unresolved)
    } else if rec.owner == 0 || rec.runs == 0 {
        Some(Omission::Unsubmitted)
    } else if done < rec.owner {
        Some(Omission::Inflight)
    } else {
        None
    }
}

fn result_omission(start: u64, end: u64, key_limit: bool) -> Option<Omission> {
    if start == 0 || end == 0 {
        Some(Omission::ZeroTimestamp)
    } else if end < start {
        Some(Omission::ReversedTimestamp)
    } else if key_limit {
        Some(Omission::KeyLimit)
    } else {
        None
    }
}

fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

// A random offset in each block. A fixed every-N sampler can always hit the
// same material in a repeating draw loop. The unsampled path is thread-local.
fn selected() -> bool {
    #[cfg(test)]
    if SELECT_ONE.with(|v| v.replace(false)) { return true; }
    thread_local! {
        static STATE: Cell<(u64, u64)> = Cell::new((0, THREADS.fetch_add(1, Relaxed)));
    }
    STATE.with(|s| {
        let (seq, mut seed) = s.get();
        if seq % PERIOD == 0 {
            seed = mix(seed.wrapping_add(0x9e3779b97f4a7c15));
        }
        s.set((seq.wrapping_add(1), seed));
        seq % PERIOD == seed % PERIOD
    })
}

#[cfg(test)]
thread_local! { static SELECT_ONE: Cell<bool> = const { Cell::new(false) }; }

#[cfg(test)]
pub(crate) fn select_one_conditional_test() {
    SELECT_ONE.with(|v| v.set(true));
    RELOCATION_CANDIDATES.store(0, Relaxed);
}

#[cfg(test)]
pub(crate) fn relocation_test_counts() -> [u64;4] {
    RELOCATION_OUTCOMES.each_ref().map(|c| c.load(Relaxed))
}

#[cfg(test)]
pub(crate) fn check_conditional_test(list: &HostList, identity: usize) -> f64 {
    list.gpu_samples.finish();
    let key = ("relocation-indirect", "relocation smoke".to_string(), identity);
    let row = ROWS.lock().unwrap().remove(&key).expect("conditional timer must retire");
    assert_eq!(row.count, 1, "a classified command must have one timestamp pair");
    1_000_000.0 * row.ticks as f64 / GPU.get().unwrap().as_ref().unwrap().frequency as f64
}

#[derive(Default)]
pub(super) struct Recorder {
    active: AtomicBool,
    inner: Mutex<Recording>,
}

#[derive(Default)]
struct Recording {
    page: Option<usize>,
    ops: Vec<Op>,
    relocation_result: bool,
    resolved: bool,
    owner: u64,
    runs: u32,
    submitted_present: u64,
}

struct Op {
    class: &'static str,
    pipeline: String,
    object: usize,
}

struct Queries {
    heap: ID3D12QueryHeap,
    back: ID3D12Resource,
    data: usize,
    fence: ID3D12Fence,
    frequency: u64,
    pages: Mutex<[Option<u64>; PAGES]>,
}

static GPU: OnceLock<Option<Queries>> = OnceLock::new();
static RELOCATION_CANDIDATES: AtomicU64 = AtomicU64::new(0);
// Fourth category is present only for the optional V5 classifier.
static RELOCATION_OUTCOMES: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

fn relocation_offset(page: usize) -> u64 {
    (16 * PAGES * PAIRS) as u64 + relocation_sample_bytes() * page as u64
}

fn relocation_sample_bytes() -> u64 {
    if crate::relocation::partial_mode() == crate::relocation::PartialMode::Off { 4 } else { 16 }
}

fn v5_outcome(mode: crate::relocation::PartialMode, [x,y,z,reason]: [u32;4]) -> usize {
    use crate::relocation::PartialMode;
    match (x,y,z,reason) {
        (0,1,1,0) => 0,
        (1,1,1,1) => 1,
        (0,1,1,3) if mode == PartialMode::Act => 3,
        (1,1,1,3) if mode == PartialMode::Observe => 3,
        _ => 2,
    }
}

impl Queries {
    fn new(host: &Host) -> Option<Self> {
        let count = (2 * PAGES * PAIRS) as u32;
        let mut heap = None;
        let mut data = std::ptr::null_mut();
        // SAFETY: one device owns these resources for the process lifetime.
        unsafe {
            host.device
                .CreateQueryHeap(
                    &D3D12_QUERY_HEAP_DESC {
                        Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                        Count: count,
                        NodeMask: 0,
                    },
                    &mut heap,
                )
                .ok()?;
            let back = host.read_back_buffer(relocation_offset(PAGES))?;
            back.Map(0, None, Some(&mut data)).ok()?;
            let frequency = host.queue.GetTimestampFrequency().ok()?;
            if frequency == 0 {
                return None;
            }
            Some(Self {
                heap: heap?,
                back,
                data: data as usize,
                fence: host.fence.clone(),
                frequency,
                pages: Mutex::new([None; PAGES]),
            })
        }
    }

    fn page(&self) -> Result<usize, Omission> {
        let mut pages = self.pages.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: our permanent direct queue fence.
        let done = unsafe { self.fence.GetCompletedValue() };
        if done == u64::MAX {
            return Err(Omission::DeviceRemoved);
        }
        let i = pages
            .iter()
            .position(|f| f.is_none_or(|v| v <= done))
            .ok_or(Omission::RingFull)?;
        // An open or closed list retains exclusive ownership up to reset.
        pages[i] = Some(u64::MAX);
        Ok(i)
    }
}

#[derive(Default)]
struct Row {
    count: u64,
    ticks: u64,
    max: u64,
    first_present: u64,
    last_present: u64,
}
type Key = (&'static str, String, usize);
static ROWS: std::sync::LazyLock<Mutex<HashMap<Key, Row>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

impl HostList {
    /// Observe the private V4 indirect X argument or the V5 decision DWORD.
    /// Neither sampling path touches guest data or waits for the direct queue.
    pub(crate) fn sample_relocation_result(&self, args: &ID3D12Resource) {
        if !enabled() || RELOCATION_CANDIDATES.fetch_add(1, Relaxed) % 128 != 0 {
            return;
        }
        let Some(Some(gpu)) = GPU.get() else {
            RELOCATION_OUTCOMES[2].fetch_add(1, Relaxed);
            return;
        };
        let mut rec = self
            .gpu_samples
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if rec.resolved || rec.relocation_result {
            RELOCATION_OUTCOMES[2].fetch_add(1, Relaxed);
            return;
        }
        let page = match rec.page.map_or_else(|| gpu.page(), Ok) {
            Ok(p) => p,
            Err(_) => {
                RELOCATION_OUTCOMES[2].fetch_add(1, Relaxed);
                return;
            }
        };
        rec.page = Some(page);
        rec.relocation_result = true;
        self.gpu_samples
            .active
            .store(true, std::sync::atomic::Ordering::Release);
        // SAFETY: ExecuteIndirect already recorded its read; restore exactly
        // the state expected by the list's private indirect-scratch recycler.
        unsafe {
            self.list.ResourceBarrier(&[super::transition(
                args,
                D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            )]);
            self.list.CopyBufferRegion(&gpu.back, relocation_offset(page), args, 0, relocation_sample_bytes());
            self.list.ResourceBarrier(&[super::transition(
                args,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
                D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT,
            )]);
        }
    }

    #[inline]
    pub(crate) fn gpu_operation(
        &self,
        class: &'static str,
        identity: impl FnOnce() -> (usize, String),
        work: impl FnOnce(),
    ) {
        self.gpu_samples
            .operation(&self.list, class, identity, work);
    }
}

impl Recorder {
    #[inline]
    pub(super) fn operation(
        &self,
        list: &ID3D12GraphicsCommandList,
        class: &'static str,
        identity: impl FnOnce() -> (usize, String),
        work: impl FnOnce(),
    ) {
        if enabled() && selected() {
            self.measured_operation(list, class, identity, work);
        } else {
            work();
        }
    }

    #[cold]
    fn measured_operation(
        &self,
        list: &ID3D12GraphicsCommandList,
        class: &'static str,
        identity: impl FnOnce() -> (usize, String),
        work: impl FnOnce(),
    ) {
        let Some(gpu) = GPU
            .get_or_init(|| {
                let gpu = Queries::new(super::host()?);
                if gpu.is_none() {
                    tracing::warn!(target:"victory_v3", "Maximum V4 GPU queries unavailable");
                }
                gpu
            })
            .as_ref()
        else {
            Omission::Unavailable.record(1);
            work();
            return;
        };
        let mut rec = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let page = match list_omission(rec.resolved, rec.ops.len()) {
            Some(reason) => Err(reason),
            None => rec.page.map_or_else(|| gpu.page(), Ok),
        };
        match page {
            Ok(page) => {
                rec.page = Some(page);
                let index = (2 * (page * PAIRS + rec.ops.len())) as u32;
                self.active
                    .store(true, std::sync::atomic::Ordering::Release);
                let (object, pipeline) = identity();
                rec.ops.push(Op {
                    class,
                    pipeline,
                    object,
                });
                // SAFETY: the list is open and solely recorded by this caller.
                // The page is exclusive until the list is no longer executable.
                unsafe {
                    list.EndQuery(&gpu.heap, D3D12_QUERY_TYPE_TIMESTAMP, index);
                }
                work();
                unsafe {
                    list.EndQuery(&gpu.heap, D3D12_QUERY_TYPE_TIMESTAMP, index + 1);
                }
            }
            Err(reason) => {
                drop(rec);
                reason.record(1);
                work();
            }
        }
    }

    pub(super) fn resolve(&self, list: &ID3D12GraphicsCommandList) {
        if !self.active.load(std::sync::atomic::Ordering::Acquire) {
            return;
        }
        let rec = &mut *self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(page) = rec.page
            && !rec.resolved
            && let Some(Some(gpu)) = GPU.get()
        {
            if rec.ops.is_empty() {
                // CopyBufferRegion already writes an outcome-only page.
                rec.resolved = rec.relocation_result;
                return;
            }
            let first = (2 * page * PAIRS) as u32;
            // SAFETY: every query in this contiguous range was ended in
            // this list. Fence retirement precedes a CPU read or reuse.
            unsafe {
                list.ResolveQueryData(
                    &gpu.heap,
                    D3D12_QUERY_TYPE_TIMESTAMP,
                    first,
                    2 * rec.ops.len() as u32,
                    &gpu.back,
                    8 * u64::from(first),
                );
            }
            rec.resolved = true;
        }
    }

    pub(super) fn submitted(&self, fence: u64) {
        if !self.active.load(std::sync::atomic::Ordering::Acquire) {
            return;
        }
        let rec = &mut *self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if rec.resolved {
            rec.owner = fence;
            rec.runs = rec.runs.saturating_add(1);
            rec.submitted_present = crate::queue::presents_so_far();
        }
    }

    pub(super) fn finish(&self) {
        if !self.active.swap(false, std::sync::atomic::Ordering::AcqRel) {
            return;
        }
        let mut rec = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(page) = rec.page.take() else {
            return;
        };
        let gpu = GPU
            .get()
            .and_then(Option::as_ref)
            .expect("a page has a pool");
        // SAFETY: a completed signal covers both the actual recorded command
        // and its resolve. A never-submitted or replayed list has no unique
        // result. Discard it; never block the caller or read a live mapping.
        let done = unsafe { gpu.fence.GetCompletedValue() };
        let complete = done != u64::MAX && rec.owner != 0 && done >= rec.owner;
        if rec.relocation_result {
            let bucket = if retirement_omission(&rec, done).is_none() {
                // SAFETY: this submitted list ran exactly once, finished and still owns its page.
                let p = unsafe { (gpu.data as *const u8).add(relocation_offset(page) as usize).cast::<u32>() };
                let mode = crate::relocation::partial_mode();
                if mode == crate::relocation::PartialMode::Off {
                    match unsafe { p.read_volatile() } { 0 => 0, 1 => 1, _ => 2 }
                } else {
                    // One sparse copy covers both the actual indirect arguments and the
                    // separate shader reason. Contradictory or malformed pairs are unusable.
                    v5_outcome(mode, unsafe { p.cast::<[u32;4]>().read_volatile() })
                }
            } else {
                2
            };
            RELOCATION_OUTCOMES[bucket].fetch_add(1, Relaxed);
        }
        if let Some(reason) = retirement_omission(&rec, done) {
            reason.record(rec.ops.len() as u64);
        } else {
            let mut rows = ROWS.lock().unwrap_or_else(|e| e.into_inner());
            let present = rec.submitted_present;
            for (n, op) in rec.ops.drain(..).enumerate() {
                let at = (2 * (page * PAIRS + n)) as isize;
                let (start, end) = unsafe {
                    let p = (gpu.data as *const u64).offset(at);
                    (p.read_volatile(), p.add(1).read_volatile())
                };
                let key = (op.class, op.pipeline, op.object);
                if let Some(reason) =
                    result_omission(start, end, rows.len() >= KEYS && !rows.contains_key(&key))
                {
                    reason.record(1);
                    continue;
                }
                let row = rows.entry(key).or_default();
                if row.count == 0 {
                    row.first_present = present;
                }
                row.first_present = row.first_present.min(present);
                row.last_present = row.last_present.max(present);
                row.count += 1;
                row.ticks += end - start;
                row.max = row.max.max(end - start);
            }
        }
        gpu.pages.lock().unwrap_or_else(|e| e.into_inner())[page] =
            (!complete && rec.owner != 0).then_some(rec.owner);
        *rec = Recording::default();
    }
}

pub(super) fn submitted(runs: &[&HostList], fence: u64) {
    if enabled() && GPU.get().is_some() {
        for list in runs {
            list.gpu_samples.submitted(fence);
        }
    }
}

pub(super) fn line() {
    if !enabled() {
        return;
    }
    let Some(pool) = GPU.get() else {
        return;
    };
    let rows = std::mem::take(&mut *ROWS.lock().unwrap_or_else(|e| e.into_inner()));
    let mut ranked: Vec<_> = rows.into_iter().collect();
    ranked.sort_unstable_by_key(|(_, v)| std::cmp::Reverse(v.ticks));
    let samples: u64 = ranked.iter().map(|(_, v)| v.count).sum();
    let counts = OMITTED.each_ref().map(|n| n.swap(0, Relaxed));
    let omitted: u64 = counts.iter().sum();
    let [free, original, unavailable, partial] = RELOCATION_OUTCOMES.each_ref().map(|c| c.swap(0, Relaxed));
    if free + original + unavailable + partial != 0 {
        let mode = crate::relocation::partial_mode();
        if mode == crate::relocation::PartialMode::Off {
            tracing::info!(target:"victory_v3", free,original,unavailable,period=128,"V4 sampled relocation GPU outcomes");
        } else {
            tracing::info!(target:"victory_v3", ?mode, v4_hit=free, partial_no_move=partial, stock_fallback=original,
                unavailable,period=128,"Maximum V5 sampled relocation GPU outcomes");
        }
    }
    if samples == 0 && omitted == 0 {
        return;
    }
    let us = |ticks| {
        pool.as_ref()
            .map_or(0.0, |gpu| ticks as f64 * 1e6 / gpu.frequency as f64)
    };
    let shown = ranked.len().min(16);
    tracing::info!(target:"victory_v3", samples, omitted, keys=ranked.len(), shown,
        other_samples=ranked[shown..].iter().map(|(_,v)|v.count).sum::<u64>(),
        other_us=us(ranked[shown..].iter().map(|(_,v)|v.ticks).sum()), period=PERIOD,
        omit_ring_full=counts[Omission::RingFull as usize],
        omit_list_full=counts[Omission::ListFull as usize],
        omit_after_resolve=counts[Omission::AfterResolve as usize],
        omit_reexecuted=counts[Omission::Reexecuted as usize],
        omit_inflight=counts[Omission::Inflight as usize],
        omit_unsubmitted=counts[Omission::Unsubmitted as usize],
        omit_unresolved=counts[Omission::Unresolved as usize],
        omit_zero_timestamp=counts[Omission::ZeroTimestamp as usize],
        omit_reversed_timestamp=counts[Omission::ReversedTimestamp as usize],
        omit_key_limit=counts[Omission::KeyLimit as usize],
        omit_device_removed=counts[Omission::DeviceRemoved as usize],
        omit_unavailable=counts[Omission::Unavailable as usize],
        "Maximum V4 GPU pass coverage");
    for ((class, pipeline, object), v) in ranked.into_iter().take(shown) {
        tracing::info!(target:"victory_v3", class, pipeline, object, samples=v.count,
            sum_us=us(v.ticks), max_us=us(v.max), first_present=v.first_present,
            last_present=v.last_present, "Maximum V4 GPU pass sample");
    }
}

#[cfg(test)]
mod tests;
