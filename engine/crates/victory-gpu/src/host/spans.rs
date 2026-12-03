//! Diagnostics: how long the card itself works on our submissions, by its own
//! timestamps (`VICTORY_CARD_SPANS=1`). The clock of the frame line
//! (`card_clock_line`) counts from the call that sends a submission to the
//! moment a thread of ours wakes behind its last signal: the time the system
//! takes to hand a submission to the card and to report it done is in it, 40
//! times a frame. Here two lists made once, of nothing but a timestamp, stand
//! around each submission.

use std::sync::Mutex;

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::Host;

/// Submissions stamped before the first stamps are read and used again.
const SPANS: usize = 512;
const SAMPLE_RING: usize = 16;
static CANDIDATES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn sample_submission(sequence: u64) -> bool {
    // Two adjacent submissions give a real inter-submission gap. Vary the
    // offset in each block to avoid locking the sample to a repetitive pass.
    let block = sequence / 32;
    let mixed = (block ^ (block >> 17)).wrapping_mul(0x9e3779b97f4a7c15);
    let offset = (mixed >> 32) % 31;
    (offset..offset + 2).contains(&(sequence % 32))
}

/// The stamps of one queue's submissions.
pub(super) struct Spans {
    _allocator: ID3D12CommandAllocator,
    _heap: ID3D12QueryHeap,
    _back: ID3D12Resource,
    /// The mapped results, two a submission.
    data: usize,
    lists: Vec<ID3D12CommandList>,
    ticks_per_ms: f64,
    next: usize,
    fence: ID3D12Fence,
    // Fence value and submission sequence that own each query pair.
    owner: [(u64, u64); SPANS],
    sequence: u64,
    last_read: u64,
    skipped: u64,
    sums: Sums,
}

// SAFETY: free-threaded objects and a mapping only read behind a lock.
unsafe impl Send for Spans {}

/// What the stamps read so far add up to.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Sums {
    /// Submissions, ticks the card worked on them, ticks between them.
    count: u64,
    busy: u64,
    between: u64,
    /// Ticks of the longest one, and the last one's end.
    longest: u64,
    last: u64,
    gaps: u64,
}

impl Sums {
    /// A submission that ran from `start` to `end` (card ticks), after those
    /// before it. The start's stamp may be of before the last one's end: the
    /// part before that end is the last one's.
    #[cfg(test)]
    fn add(&mut self, start: u64, end: u64) {
        self.observe(start,end,true);
    }

    fn observe(&mut self, start: u64, end: u64, adjacent: bool) {
        if start == 0 || end < start {
            return;
        }
        let start = start.max(self.last);
        let took = end.saturating_sub(start);
        if adjacent && self.last != 0 {
            self.between += start - self.last;
            self.gaps += 1;
        }
        self.count += 1;
        self.busy += took;
        self.longest = self.longest.max(took);
        self.last = end.max(self.last);
    }
}

fn readable(owner: u64, completed: u64) -> bool {
    owner != 0 && completed != u64::MAX && completed >= owner
}

fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_CARD_SPANS").is_some_and(|v| v == "1"))
}

static SPANS_MADE: Mutex<Option<Option<Spans>>> = Mutex::new(None);

impl Host {
    /// The lists that go in front of and behind a submission about to be
    /// sent to the drawing queue, if stamps are asked for.
    pub(super) fn span_lists(&self, signal: u64) -> Option<[ID3D12CommandList; 2]> {
        let sampled = !on();
        let seq = if sampled {
            if !super::pass_samples::enabled() { return None; }
            let seq = CANDIDATES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if !sample_submission(seq) { return None; }
            seq + 1
        } else { 0 };
        let mut made = SPANS_MADE.lock().unwrap_or_else(|e| e.into_inner());
        let spans = made
            .get_or_insert_with(|| {
                self.make_spans(if sampled { SAMPLE_RING } else { SPANS })
                    .inspect_err(|e| tracing::warn!(error = %e, "no stamps around submissions"))
                    .ok()
            })
            .as_mut()?;
        if spans.fence.as_raw() != self.fence.as_raw() { return None; }
        let i = spans.next;
        spans.sequence = if sampled { seq } else { spans.sequence + 1 };
        let (previous, sequence) = spans.owner[i];
        if previous != 0 {
            // SAFETY: a live queue fence. Removal or an in-flight owner must not
            // cause a CPU read or command list reuse. Never wait for diagnostics.
            let completed = unsafe { self.fence.GetCompletedValue() };
            if !readable(previous, completed) {
                spans.skipped += 1;
                return None;
            }
            // SAFETY: both ResolveQueryData commands precede the completed signal.
            let (start, end) = unsafe {
                let at = (spans.data as *const u64).add(2 * i);
                (at.read_volatile(), at.add(1).read_volatile())
            };
            spans.sums.observe(start, end, sequence == spans.last_read + 1);
            spans.last_read = sequence;
        }
        spans.owner[i] = (signal, spans.sequence);
        spans.next = (i + 1) % (spans.lists.len() / 2);
        Some([spans.lists[2 * i].clone(), spans.lists[2 * i + 1].clone()])
    }

    fn make_spans(&self, size: usize) -> windows::core::Result<Spans> {
        let device = &self.device;
        // SAFETY: plain object creation; lists of one allocator recorded one
        // after the other.
        unsafe {
            let mut heap: Option<ID3D12QueryHeap> = None;
            device.CreateQueryHeap(
                &D3D12_QUERY_HEAP_DESC {
                    Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                    Count: 2 * size as u32,
                    NodeMask: 0,
                },
                &mut heap,
            )?;
            let heap = heap.ok_or_else(windows::core::Error::empty)?;
            let back = self.read_back_buffer(16 * size as u64).ok_or_else(windows::core::Error::empty)?;
            let mut data = std::ptr::null_mut();
            back.Map(0, None, Some(&mut data))?;
            std::ptr::write_bytes(data.cast::<u8>(), 0, 16 * size);
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let mut lists = Vec::with_capacity(2 * size);
            for i in 0..2 * size as u32 {
                let list: ID3D12GraphicsCommandList =
                    device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
                list.EndQuery(&heap, D3D12_QUERY_TYPE_TIMESTAMP, i);
                list.ResolveQueryData(&heap, D3D12_QUERY_TYPE_TIMESTAMP, i, 1, &back, u64::from(i) * 8);
                list.Close()?;
                lists.push(list.cast()?);
            }
            Ok(Spans {
                _allocator: allocator,
                _heap: heap,
                _back: back,
                data: data as usize,
                lists,
                ticks_per_ms: self.queue.GetTimestampFrequency()? as f64 / 1000.0,
                next: 0,
                fence: self.fence.clone(),
                owner: [(0, 0); SPANS],
                sequence: 0, last_read: 0, skipped: 0,
                sums: Sums::default(),
            })
        }
    }
}

/// The GPU timestamps the title was given since the last frame-rate line:
/// how many, how often a later one was 1 ms or more after the one before
/// (written with another submission), and where the first few lie.
static STAMPED: Mutex<(u64, u64, u64, Vec<usize>)> = Mutex::new((0, 0, 0, Vec::new()));

/// The title's GPU timestamp at `at` was given the value `now` (ticks of 10
/// ns).
#[cfg(feature = "diagnostics")]
pub(crate) fn stamped(at: usize, now: u64) {
    if !on() {
        return;
    }
    let mut s = STAMPED.lock().unwrap_or_else(|e| e.into_inner());
    s.0 += 1;
    s.1 += u64::from(now.saturating_sub(s.2) > 100_000);
    s.2 = now;
    if s.3.len() < 64 && !s.3.contains(&at) {
        s.3.push(at);
        tracing::info!(address = format_args!("{at:#x}"), now, "a GPU timestamp of the title");
    }
}

/// The viewports' sizes seen (each said once): whether the title draws its
/// scene at sizes of its choice.
#[cfg(feature = "diagnostics")]
pub(crate) fn viewport(width: u32, height: u32) {
    if !on() || width < 1024 || height < 576 {
        return;
    }
    static SEEN: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.len() < 200 && !seen.contains(&(width, height)) {
        seen.push((width, height));
        tracing::info!(width, height, "a viewport of the title");
    }
}

/// For the frame-rate line: what the stamps read since the last one say, per
/// frame (they are of some [`SPANS`] submissions ago).
pub(super) fn line(frames: f64) {
    let sparse = !on();
    if sparse && !super::pass_samples::enabled() { return; }
    {
        let mut s = STAMPED.lock().unwrap_or_else(|e| e.into_inner());
        if s.0 > 0 {
            tracing::info!(
                "GPU timestamps the title asked for per frame: {:.1}, in {:.1} groups written at one time",
                s.0 as f64 / frames,
                s.1 as f64 / frames
            );
        }
        (s.0, s.1) = (0, 0);
    }
    let mut made = SPANS_MADE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(Some(spans)) = made.as_mut() else {
        return;
    };
    if sparse {
        retire_ready(spans);
    }
    let last = spans.sums.last;
    let s = std::mem::replace(&mut spans.sums, Sums { last, ..Sums::default() });
    let skipped = std::mem::take(&mut spans.skipped);
    let ms = |ticks: u64| ticks as f64 / spans.ticks_per_ms / frames;
    if sparse {
        static LAST_CANDIDATES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let now = CANDIDATES.load(std::sync::atomic::Ordering::Relaxed);
        let eligible = now.saturating_sub(LAST_CANDIDATES.swap(now, std::sync::atomic::Ordering::Relaxed));
        tracing::info!(target:"victory_v3", samples=s.count, adjacent_gaps=s.gaps, skipped, eligible,
            sum_us=s.busy as f64 * 1000.0 / spans.ticks_per_ms,
            gap_sum_us=s.between as f64 * 1000.0 / spans.ticks_per_ms,
            max_us=s.longest as f64 * 1000.0 / spans.ticks_per_ms,
            "Maximum V4 GPU submission sample");
        return;
    }
    tracing::info!(target: "victory_v3", frames = frames as u64, submissions = s.count, skipped, busy_ms = ms(s.busy), gap_ms = ms(s.between), longest_ms = s.longest as f64 / spans.ticks_per_ms, "retired direct queue timestamps");
    tracing::info!(
        "the card's own stamps per frame: {:.1} submissions, working {:.1} ms, idle between them {:.1} ms, the longest {:.1} ms",
        s.count as f64 / frames,
        ms(s.busy),
        ms(s.between),
        s.longest as f64 / spans.ticks_per_ms
    );
}

fn retire_ready(spans: &mut Spans) {
    // Only completed brackets contribute. Save prior end separately from
    // adjacency; a missing or unsampled submission breaks only gap coverage.
    let completed = unsafe { spans.fence.GetCompletedValue() };
    let mut pending: Vec<_> = spans.owner[..SAMPLE_RING].iter().enumerate()
        .filter_map(|(i,&(f,s))| readable(f, completed).then_some((s,i))).collect();
    pending.sort_unstable();
    for (sequence, i) in pending {
        let (start, end) = unsafe {
            let at = (spans.data as *const u64).add(2 * i);
            (at.read_volatile(), at.add(1).read_volatile())
        };
        spans.sums.observe(start, end, sequence == spans.last_read + 1);
        spans.last_read = sequence;
        spans.owner[i] = (0,0);
    }
}

#[cfg(test)]
pub(super) fn test_sparse_retired() -> (u64,u64,u64) {
    let mut made = SPANS_MADE.lock().unwrap_or_else(|e|e.into_inner());
    let spans = made.as_mut().and_then(Option::as_mut).unwrap();
    retire_ready(spans);
    (spans.sums.count,spans.sums.gaps,spans.sums.busy)
}

#[cfg(test)]
mod tests {
    use super::Sums;
    #[test]
    fn sparse_samples_do_not_count_an_unsampled_gap_or_an_overlap() {
        for block in 0..12 {
            let selected:Vec<_>=(block*32..(block+1)*32).filter(|&s| super::sample_submission(s)).collect();
            assert_eq!(selected.len(),2); assert_eq!(selected[0]+1,selected[1]);
        }
        let mut sums=Sums::default();
        sums.observe(100,150,false);
        sums.observe(130,180,false);
        sums.observe(220,260,false);
        sums.observe(280,290,true);
        assert_eq!((sums.count,sums.busy,sums.gaps,sums.between),(4,130,1,20));
    }
    #[test]
    fn query_slots_require_a_completed_live_fence() {
        assert!(!super::readable(91, 90));
        assert!(super::readable(91, 91));
        assert!(super::readable(91, 93));
        assert!(!super::readable(91, u64::MAX));
        assert!(!super::readable(0, 0));
    }

    #[test]
    fn submissions_add_up_without_counting_anything_twice() {
        let mut s = Sums::default();
        s.add(100, 150);
        s.add(140, 200); // began before the last one ended
        s.add(260, 270);
        assert_eq!((s.count, s.busy, s.between, s.longest, s.last), (3, 110, 60, 50, 270));
        // Never written, or nonsense: nothing.
        s.add(0, 0);
        s.add(300, 290);
        assert_eq!(s.count, 3);
        // Whole inside the last one.
        s.add(265, 268);
        assert_eq!((s.count, s.busy, s.between), (4, 110, 60));
    }
}
