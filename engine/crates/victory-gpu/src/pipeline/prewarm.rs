//! Prepare the eight repeatedly expensive city compute pipelines before the title
//! asks. Hand over an actual PSO from *this process*; driver blobs with static
//! samplers cannot safely cross processes. The title still creates its own objects.
use super::{Shader, host::HostPipeline};
use std::io::{Read, Seek, SeekFrom};
use std::sync::{Arc, Condvar, Mutex, Once, OnceLock};
use std::time::Instant;

// The first eight compute entries from the V3 private book ranked by slow
// preparation maxima that *increased in that session*, all previously drawn.
// Offsets are untrusted hints. An older, missing or different book falls back
// without scanning it. The shader bytes are never part of the executable.
const SEEDS: [(&str, &str, u64); 8] = [
    (
        "ff1bee60b64d95bbaf6e149f28f97792",
        "926c46bab3b86bd63efed266b647bb5b9d24b39a28f7ff6ece3b895ae7806c6e",
        59328987,
    ),
    (
        "891a2b39a921702de2925e30a887f3f5",
        "a31407f77c16d796b9b532ac7f3b3b52527b44d271224557823a58dfc767726a",
        10210450,
    ),
    (
        "493e8f871b334161f67c9d6ae8992cc7",
        "a10179ab7eda0dc31233baf0fb7b712aee007282c7a3d824620cb0cc8838d7ec",
        59431998,
    ),
    (
        "cda6b7d55cda540239365e05ec047434",
        "af2fa61072fabb44e746c70677864dbaa44652775d1a50b82600e204d9d8db16",
        9598032,
    ),
    (
        "1e1da8f4e17c770886fe920918b85939",
        "512416d975ace48b3f3779545f6ac3bc9a66d2c94791d9fc3e909af79961730a",
        9638001,
    ),
    (
        "9d9c6662592dcad240084623203c26a1",
        "2d1a812e23c2b70f3f74e85908939c3edd01b8d2d4ea8935a3249d46495c28ca",
        22702906,
    ),
    (
        "ad96668a2ec545fc83e1c19ff0a1162c",
        "c5c4a7e31b5aa399549d6337ce11f30d050dde2bb110e481d27a8a7b105a3f7b",
        23167931,
    ),
    (
        "f52a80119e69814357f82588eec7c5d5",
        "764ca63daec9c61661b7e38955679c46ec6d6ad9e0980f8d46e195e5e8a0a16e",
        7603427,
    ),
];

#[cfg(test)]
static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(test)]
static PREPARED: [std::sync::atomic::AtomicUsize; 8] =
    [const { std::sync::atomic::AtomicUsize::new(0) }; 8];

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_MAX_V4_COMPUTE_PREWARM"))
}

enum State<T> {
    Available,
    Working,
    Ready(T),
    Consumed,
}
struct Slot<T> {
    state: Mutex<State<T>>,
    changed: Condvar,
}
impl<T> Slot<T> {
    const fn new() -> Self {
        Self {
            state: Mutex::new(State::Available),
            changed: Condvar::new(),
        }
    }
    fn claim(&self) -> Option<Worker<'_, T>> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(*s, State::Available) {
            *s = State::Working;
            Some(Worker(self))
        } else {
            None
        }
    }
    fn take(&self) -> (Option<T>, bool) {
        let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let joined = matches!(*s, State::Working);
        let mut s = self
            .changed
            .wait_while(s, |s| matches!(s, State::Working))
            .unwrap_or_else(|e| e.into_inner());
        let value = match std::mem::replace(&mut *s, State::Consumed) {
            State::Ready(v) => Some(v),
            _ => None,
        };
        (value, joined)
    }
    fn try_ready(&self) -> Option<T> {
        let mut state = self.state.try_lock().ok()?;
        if !matches!(*state, State::Ready(_)) {
            return None;
        }
        match std::mem::replace(&mut *state, State::Consumed) {
            State::Ready(value) => Some(value),
            _ => unreachable!(),
        }
    }
}
struct Worker<'a, T>(&'a Slot<T>);
impl<T> Worker<'_, T> {
    fn publish(self, value: T) {
        *self.0.state.lock().unwrap_or_else(|e| e.into_inner()) = State::Ready(value);
        self.0.changed.notify_all();
    }
}
impl<T> Drop for Worker<'_, T> {
    fn drop(&mut self) {
        let mut s = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(*s, State::Working) {
            *s = State::Consumed;
            self.0.changed.notify_all();
        }
    }
}

static SLOTS: [Slot<HostPipeline>; SEEDS.len()] = [const { Slot::new() }; SEEDS.len()];

fn qualified_adapter() -> bool {
    use windows::Win32::Graphics::Dxgi::*;
    let Some(host) = crate::host::host() else {
        return false;
    };
    // Scope this measurement-based policy to the hardware and driver qualified
    // by the archived records and the offline replay. No cached driver code is read.
    if host.driver() != 9_007_199_255_791_708 {
        return false;
    }
    unsafe {
        CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))
            .and_then(|f| f.EnumAdapterByLuid::<IDXGIAdapter1>(host.device.GetAdapterLuid()))
            .and_then(|a| a.GetDesc1())
            .is_ok_and(|d| d.VendorId == 0x10de && d.DeviceId == 0x2860)
    }
}

fn read(file: &mut (impl Read + Seek), offset: u64, digest: &str) -> Option<Vec<u8>> {
    let expected = blake3::Hash::from_hex(digest).ok()?;
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut head = [0u8; 37];
    file.read_exact(&mut head).ok()?;
    if head[0] != 5 || &head[1..33] != expected.as_bytes() {
        return None;
    }
    let size = u32::from_le_bytes(head[33..].try_into().ok()?) as usize;
    if size == 0 || size > 64 * 1024 {
        return None;
    }
    let mut bytes = vec![0; size];
    file.read_exact(&mut bytes).ok()?;
    (blake3::hash(&bytes) == expected).then_some(bytes)
}

pub(super) fn start() {
    if !enabled() {
        return;
    }
    static START: Once = Once::new();
    START.call_once(|| {
        let Some(dir) = super::library::folder() else {
            return;
        };
        let started = std::thread::Builder::new()
            .name("victory-pso-prewarm".into())
            .spawn(move || run(&dir));
        if let Err(e) = started {
            tracing::warn!(error=%e,"compute prewarm worker unavailable");
        }
    });
}

fn run(dir: &std::path::Path) {
    use windows::Win32::System::Threading::*;
    // SAFETY: priority is set only on the newly spawned worker.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
    }
    let Ok(mut book) = std::fs::File::open(dir.join("known-shaders.bin")) else {
        return;
    };
    let Ok(history) = std::fs::read_to_string(dir.join("early-pipelines.txt")) else {
        return;
    };
    if !qualified_adapter() {
        return;
    }
    let mut ready = 0;
    let started = Instant::now();
    for (i, &(key, digest, at)) in SEEDS.iter().enumerate() {
        // Check only the recorded early list. Do not speculate on a cold profile.
        if !history.lines().any(|s| s == key) {
            continue;
        }
        let Some(bytes) = read(&mut book, at, digest) else {
            continue;
        };
        let shader = super::shader("compute", &bytes);
        if shader.stage != "compute"
            || super::make::left_out(std::slice::from_ref(&shader)).is_some()
        {
            continue;
        }
        let Some(job) = SLOTS[i].claim() else {
            continue;
        };
        let began = Instant::now();
        if let Some(p) = HostPipeline::new(std::slice::from_ref(&shader), None) {
            #[cfg(test)]
            {
                use windows::core::Interface;
                PREPARED[i].store(
                    p.pso.as_raw() as usize,
                    std::sync::atomic::Ordering::Relaxed,
                );
            }
            job.publish(p);
            ready += 1;
            tracing::info!(target:"victory_v3",key,driver_and_prepare_us=began.elapsed().as_micros() as u64,"V4 live compute PSO prepared");
        }
    }
    tracing::info!(target:"victory_v3",ready,elapsed_ms=started.elapsed().as_millis() as u64,"V4 compute prewarm finished");
    #[cfg(test)]
    DONE.store(true, std::sync::atomic::Ordering::Release);
}

fn identify<'a>(key: &str, shaders: &'a [Arc<Shader>]) -> Option<(usize, &'a Arc<Shader>)> {
    if !enabled() {
        return None;
    }
    let [s] = shaders else {
        return None;
    };
    if s.stage != "compute" {
        return None;
    }
    let i = SEEDS.iter().position(|&(k, _, _)| k == key)?;
    if blake3::hash(&s.container).to_hex().as_str() != SEEDS[i].1 {
        return None;
    }
    Some((i, s))
}

pub(super) fn try_ready(key: &str, shaders: &[Arc<Shader>]) -> Option<HostPipeline> {
    let (i, s) = identify(key, shaders)?;
    let begin = Instant::now();
    let p = SLOTS[i].try_ready()?;
    if !(p.compute && p.stages.len() == 1 && Arc::ptr_eq(&p.stages[0].shader, s)) {
        return None;
    }
    super::events::live_hit(begin);
    tracing::info!(target:"victory_v3",key,live_hit=true,joined=false,at_creation=true,host_worker_us=0,"V4 live compute PSO request");
    Some(p)
}

pub(super) fn take(key: &str, shaders: &[Arc<Shader>]) -> Option<HostPipeline> {
    let (i, s) = identify(key, shaders)?;
    let begin = Instant::now();
    let (p, joined) = SLOTS[i].take();
    let success =
        p.filter(|p| p.compute && p.stages.len() == 1 && Arc::ptr_eq(&p.stages[0].shader, s));
    if success.is_some() {
        super::events::live_hit(begin);
    }
    tracing::info!(target:"victory_v3",key,live_hit=success.is_some(),joined,host_worker_us=begin.elapsed().as_micros() as u64,
        "V4 live compute PSO request");
    success
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_header_payload_stage_and_bounds() {
        let bytes = b"bounded shader";
        let hash = blake3::hash(bytes);
        let text = hash.to_hex();
        let mut record = vec![5];
        record.extend(hash.as_bytes());
        record.extend((bytes.len() as u32).to_le_bytes());
        record.extend(bytes);
        let load = |bytes: &[u8], off| read(&mut std::io::Cursor::new(bytes), off, &text);
        assert_eq!(load(&record, 0).as_deref(), Some(bytes.as_slice()));
        assert!(load(&record, 1).is_none());
        record[36] = 1;
        assert!(load(&record, 0).is_none());
        record[36] = 0;
        record[0] = 4;
        assert!(load(&record, 0).is_none());
        record[0] = 5;
        *record.last_mut().unwrap() ^= 1;
        assert!(load(&record, 0).is_none());
    }
    #[test]
    fn early_demand_prevents_duplicate_work_and_failure_releases_waiters() {
        let cold = Slot::<u8>::new();
        assert!(cold.try_ready().is_none());
        assert_eq!(cold.take(), (None, false));
        assert!(cold.claim().is_none());
        for result in [None, Some(73)] {
            let s = Slot::new();
            let worker = s.claim().unwrap();
            assert!(s.try_ready().is_none());
            assert!(s.claim().is_none());
            std::thread::scope(|scope| {
                let pending = scope.spawn(|| s.take().0);
                if let Some(n) = result {
                    worker.publish(n)
                } else {
                    drop(worker)
                }
                assert_eq!(pending.join().unwrap(), result);
            });
            assert_eq!(s.take(), (None, false));
            assert!(s.claim().is_none());
        }
    }
    #[test]
    #[ignore = "V3 private cache and RTX 4070 Laptop; exercise exact compute pipeline hand-off"]
    fn measured_archive_handoff() {
        use std::io::Write;
        use std::path::PathBuf;
        use windows::core::Interface;
        let source = PathBuf::from(std::env::var_os("VICTORY_TEST_SOURCE_CACHE").unwrap());
        let scratch = tempfile::tempdir().unwrap();
        let pipelines = scratch.path().join("pipelines");
        let shaders = scratch.path().join("shaders");
        std::fs::create_dir_all(&pipelines).unwrap();
        for f in [
            "host-pipelines.bin",
            "static-samplers.txt",
            "early-pipelines.txt",
        ] {
            std::fs::copy(source.join("pipelines").join(f), pipelines.join(f)).unwrap();
        }
        crate::pipeline::library::use_pipeline_cache(pipelines.clone());
        crate::shader_cache::use_shader_cache(shaders.clone());
        assert!(qualified_adapter());
        let version = crate::shader_cache::translation();
        let mut original =
            std::fs::File::open(source.join("pipelines").join("known-shaders.bin")).unwrap();
        let mut fixture = std::fs::File::create(pipelines.join("known-shaders.bin")).unwrap();
        let mut programs = Vec::new();
        for &(key, digest, off) in &SEEDS {
            let bytes = read(&mut original, off, digest).unwrap();
            let mut h = blake3::Hasher::new();
            for p in [
                b"shader.dxil".as_slice(),
                &[0],
                &1u32.to_le_bytes(),
                &version,
                &bytes,
            ] {
                h.update(p);
            }
            let id = h.finalize().to_hex();
            let relative = PathBuf::from(&id[..2]).join(&id[2..]);
            std::fs::create_dir_all(shaders.join(&id[..2])).unwrap();
            std::fs::copy(
                source.join("shaders").join(&relative),
                shaders.join(relative),
            )
            .expect("archived translated DXIL");
            let digest = blake3::Hash::from_hex(digest).unwrap();
            fixture.seek(SeekFrom::Start(off)).unwrap();
            fixture.write_all(&[5]).unwrap();
            fixture.write_all(digest.as_bytes()).unwrap();
            fixture
                .write_all(&(bytes.len() as u32).to_le_bytes())
                .unwrap();
            fixture.write_all(&bytes).unwrap();
            programs.push((key, bytes));
        }
        drop(fixture);
        let started = Instant::now();
        if enabled() {
            start();
            while !DONE.load(std::sync::atomic::Ordering::Acquire) {
                assert!(
                    started.elapsed().as_secs() < 150,
                    "bounded worker did not finish"
                );
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        let prewarm_ms = started.elapsed().as_secs_f64() * 1000.;
        let demand = Instant::now();
        for (i, (key, bytes)) in programs.into_iter().enumerate() {
            let s = crate::pipeline::shader("compute", &bytes);
            let begin = Instant::now();
            let pending = Arc::new(crate::pipeline::make::Pending::new(vec![s.clone()], None));
            assert_eq!(pending.key(), key);
            if enabled() {
                crate::pipeline::make::early(&pending);
            }
            assert!(crate::pipeline::make::now(&pending));
            let p = crate::pipeline::make::ready(&pending).unwrap();
            assert!(p.compute && p.stages.len() == 1 && Arc::ptr_eq(&s, &p.stages[0].shader));
            if enabled() {
                assert_eq!(
                    PREPARED[i].load(std::sync::atomic::Ordering::Relaxed),
                    p.pso.as_raw() as usize
                );
            }
            println!("{key} request_us={}", begin.elapsed().as_micros());
        }
        println!(
            "prewarm={} background_ms={prewarm_ms:.3} eight_requests_ms={:.3} total_ms={:.3}",
            enabled(),
            demand.elapsed().as_secs_f64() * 1000.,
            started.elapsed().as_secs_f64() * 1000.
        );
    }
}
