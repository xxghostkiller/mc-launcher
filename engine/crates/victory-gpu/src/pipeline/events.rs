//! PSO wall times. The foreground interval is partitioned at *its own*
//! worker start and completion, not charged all other concurrently busy workers.
use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use Ordering::{Acquire, Relaxed, Release};

fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| crate::switch::on("VICTORY_MAX_V4_PSO_EVENTS"))
}

fn now() -> u64 {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    ORIGIN.get_or_init(Instant::now).elapsed().as_micros() as u64 + 1
}

pub(super) fn stamp() -> u64 {
    if enabled() { now() } else { 0 }
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) enum Route {
    #[default]
    NoDriverCall,
    LibraryHit,
    LibraryMiss,
    StaticSamplers,
    NoLibrary,
    LiveCompute,
}

#[derive(Clone, Copy, Default)]
struct Call {
    route: Route,
    us: u64,
    failed: bool,
}

thread_local! { static DRIVER: Cell<Call> = const {
    Cell::new(Call {route: Route::NoDriverCall, us: 0, failed: false})
}; }

static ROUTES: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
static DRIVER_US: AtomicU64 = AtomicU64::new(0);
static FAILED: AtomicU64 = AtomicU64::new(0);
static JOBS: AtomicU64 = AtomicU64::new(0);
static QUEUE_US: AtomicU64 = AtomicU64::new(0);
static BUILD_US: AtomicU64 = AtomicU64::new(0);
static WAIT: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

pub(super) fn driver<T, E>(route: Route, create: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
    if !enabled() {
        return create();
    }
    let t = Instant::now();
    let value = create();
    let us = t.elapsed().as_micros() as u64;
    let failed = value.is_err();
    DRIVER.set(Call { route, us, failed });
    ROUTES[route as usize].fetch_add(1, Relaxed);
    DRIVER_US.fetch_add(us, Relaxed);
    if failed {
        FAILED.fetch_add(1, Relaxed);
    }
    value
}

pub(super) fn library_hit(began: Instant) {
    if enabled() {
        DRIVER.set(Call {
            route: Route::LibraryHit,
            us: began.elapsed().as_micros() as u64,
            failed: false,
        });
        ROUTES[Route::LibraryHit as usize].fetch_add(1, Relaxed);
    }
}
pub(super) fn live_hit(began: Instant) {
    if enabled() {
        DRIVER.set(Call {
            route: Route::LiveCompute,
            us: began.elapsed().as_micros() as u64,
            failed: false,
        });
        ROUTES[Route::LiveCompute as usize].fetch_add(1, Relaxed);
    }
}

#[derive(Default)]
pub(super) struct Job(OnceLock<Box<Times>>);

#[derive(Default)]
struct Times {
    queued: AtomicU64,
    start: AtomicU64,
    end: AtomicU64,
    blocked: AtomicBool,
    reported: AtomicBool,
    call: OnceLock<Call>,
}

/// Split one foreground wait into before the worker, overlapping the worker,
/// and after the worker. Queue time covers unclaimed jobs as of the observation.
fn partition(begin: u64, end: u64, start: u64, done: u64) -> [u64; 3] {
    let s = if start == 0 {
        end
    } else {
        start.clamp(begin, end)
    };
    let e = if done == 0 { end } else { done.clamp(s, end) };
    [s - begin, e - s, end - e]
}

impl Job {
    fn times(&self) -> &Times {
        self.0.get_or_init(Default::default)
    }
    pub(super) fn queued(&self) {
        if enabled() {
            self.times().queued.store(now(), Release);
        }
    }
    pub(super) fn build<T>(&self, key: &str, make: impl FnOnce() -> T) -> T {
        if !enabled() {
            return make();
        }
        let t = self.times();
        let start = now();
        t.start.store(start, Release);
        let old = DRIVER.replace(Call::default());
        let value = make();
        let detail = DRIVER.replace(old);
        let done = now();
        let _ = t.call.set(detail);
        t.end.store(done, Release);
        let queued = t.queued.load(Acquire);
        if queued != 0 {
            QUEUE_US.fetch_add(start.saturating_sub(queued), Relaxed);
        }
        BUILD_US.fetch_add(done - start, Relaxed);
        JOBS.fetch_add(1, Relaxed);
        t.report(key);
        value
    }
    pub(super) fn waited(&self, key: &str, frame: u64, begin: u64, ready: bool) {
        if begin == 0 {
            return;
        }
        let t = self.times();
        let end = now();
        let finished = t.end.load(Acquire);
        let [queue, worker, wake] = partition(begin, end, t.start.load(Acquire), finished);
        for (counter, us) in WAIT.iter().zip([queue, worker, wake]) {
            counter.fetch_add(us, Relaxed);
        }
        if end - begin >= 200_000 {
            t.blocked.store(true, Release);
            tracing::info!(target:"victory_v3",frame,key,ready,wait_us=end-begin,before_worker_us=queue,
                worker_overlap_us=worker,after_worker_us=wake,"V4 long PSO wait");
            t.report(key);
        }
    }
}

impl Times {
    fn report(&self, key: &str) {
        if !self.blocked.load(Acquire) {
            return;
        }
        let done = self.end.load(Acquire);
        if done == 0 || self.reported.swap(true, Relaxed) {
            return;
        }
        let start = self.start.load(Acquire);
        let queued = self.queued.load(Acquire);
        let call = self.call.get().copied().unwrap_or_default();
        tracing::info!(target:"victory_v3",key,queue_known=queued!=0,
            job_queue_us=if queued==0 {0} else {start.saturating_sub(queued)},
            job_build_us=done-start,driver_route=?call.route,call_us=call.us,driver_failed=call.failed,
            "V4 blocked PSO completed");
    }
}

pub(super) fn report() {
    if !enabled() {
        return;
    }
    let jobs = JOBS.swap(0, Relaxed);
    let [before, during, after] = std::array::from_fn(|i| WAIT[i].swap(0, Relaxed));
    let [_, hits, misses, static_bypass, no_library, live] =
        std::array::from_fn(|i| ROUTES[i].swap(0, Relaxed));
    let queue = QUEUE_US.swap(0, Relaxed);
    let build = BUILD_US.swap(0, Relaxed);
    let driver = DRIVER_US.swap(0, Relaxed);
    let failures = FAILED.swap(0, Relaxed);
    if jobs
        | before
        | during
        | after
        | hits
        | misses
        | static_bypass
        | no_library
        | live
        | queue
        | build
        | driver
        | failures
        != 0
    {
        tracing::info!(target:"victory_v3",jobs,library_hits=hits,library_misses=misses,static_bypass,no_library,live_compute=live,
            driver_failures=failures,driver_create_us=driver,job_queue_us=queue,job_build_us=build,
            wait_before_worker_us=before,wait_during_worker_us=during,wait_after_worker_us=after,
            "V4 PSO interval sums");
    }
}

#[cfg(test)]
mod tests {
    use super::partition;
    #[test]
    fn wait_partition_excludes_other_work_and_covers_every_microsecond() {
        assert_eq!(partition(100, 600, 0, 0), [500, 0, 0]);
        assert_eq!(partition(100, 600, 700, 0), [500, 0, 0]);
        assert_eq!(partition(100, 600, 10, 0), [0, 500, 0]);
        assert_eq!(partition(100, 600, 120, 590), [20, 470, 10]);
        assert_eq!(partition(100, 600, 1, 95), [0, 0, 500]);
        assert_eq!(partition(100, 600, 1, 799), [0, 500, 0]);
    }
    #[test]
    #[ignore = "read-only private pipeline book; isolated temporary compiled caches; VICTORY_TEST_SLOW_PSO"]
    fn reproduce_recorded_pso() {
        use super::super::{library, make, samplers, shader};
        use std::path::PathBuf;
        let dir = PathBuf::from(std::env::var_os("VICTORY_TEST_SLOW_PSO").unwrap());
        let source = PathBuf::from(std::env::var_os("VICTORY_TEST_SOURCE_CACHE").unwrap());
        let scratch = tempfile::tempdir().unwrap();
        let pipelines = scratch.path().join("pipelines");
        let shaders = scratch.path().join("shaders");
        std::fs::create_dir_all(&pipelines).unwrap();
        for f in ["host-pipelines.bin", "static-samplers.txt"] {
            std::fs::copy(source.join("pipelines").join(f), pipelines.join(f)).unwrap();
        }
        library::use_pipeline_cache(pipelines.clone());
        samplers::use_folder(pipelines);
        crate::shader_cache::use_shader_cache(shaders.clone());
        crate::host::host().expect("hardware D3D12 device required");
        let version = crate::shader_cache::translation();
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|i| i.unwrap().path())
            .collect();
        files.sort();
        let mut totals = [0u64; 2];
        for f in files {
            let bytes = std::fs::read(&f).unwrap();
            let shader = shader("compute", &bytes);
            let mut hash = blake3::Hasher::new();
            for p in [
                b"shader.dxil".as_slice(),
                &[0],
                &1u32.to_le_bytes(),
                &version,
                &bytes,
            ] {
                hash.update(p);
            }
            let h = hash.finalize().to_hex();
            let relative = PathBuf::from(&h[..2]).join(&h[2..]);
            std::fs::create_dir_all(shaders.join(&h[..2])).unwrap();
            let copied = std::fs::copy(
                source.join("shaders").join(&relative),
                shaders.join(relative),
            )
            .is_ok();
            let pending = std::sync::Arc::new(make::Pending::new(vec![shader], None));
            assert_eq!(Some(pending.key()), f.file_stem().and_then(|v| v.to_str()));
            let start = std::time::Instant::now();
            let made = make::now(&pending);
            let real_us = start.elapsed().as_micros() as u64;
            let call = pending.events.times().call.get().unwrap();
            let start = std::time::Instant::now();
            assert_eq!(make::now(&pending), made);
            let reuse_us = start.elapsed().as_micros() as u64;
            totals[0] += real_us;
            totals[1] += reuse_us;
            println!(
                "{} translation_disk_hit={copied} made={made} route={:?} call_us={} build_us={real_us} ready_us={reuse_us}",
                pending.key(),
                call.route,
                call.us
            );
            assert!(made);
        }
        println!(
            "Total serialized workload µs: fresh_and_disk_cache={} live={}",
            totals[0], totals[1]
        );
    }
}
