use super::*;
use crate::pipeline::known::STAGES;

#[test]
fn state_keys_preserve_values_and_bound_ownership() {
    fn encode(g: &GraphicsState) -> Vec<u8> {
        let mut out = Vec::new();
        g.put(&mut out);
        out
    }
    let mut p = Pool::default();
    let a = Box::<GraphicsState>::default();
    let k = encode(&a);
    let Recipe::Shared(first) = p.intern(&k, a) else {
        panic!("first admission")
    };
    let Recipe::Shared(same) = p.intern(&k, Box::default()) else {
        panic!("hit")
    };
    assert!(Arc::ptr_eq(&first, &same));
    let other = Box::new(GraphicsState {
        sample_mask: 7,
        ..Default::default()
    });
    let key = encode(&other);
    assert_ne!(key, k);
    p.charged = LIMIT;
    assert!(matches!(p.intern(&key, other), Recipe::Owned(_)));
    drop(p);
    assert_eq!(first.description.as_ref(), first.state.describe());
    let mut odd = GraphicsState::default();
    odd.names.push(std::ffi::CString::new("POSITION").unwrap());
    assert!(!encodable(&odd));
}

// Use the installed title's private pipeline book. No guest code, assets or
// pipeline cache contents are embedded in the test or release.
#[test]
#[ignore]
fn replay_recorded_graphics_states() {
    assert!(enabled(), "set VICTORY_V2_GRAPHICS_STATES=1");
    let file = std::env::var_os("VICTORY_V2_TEST_PIPELINES").expect("path to known-pipelines.bin");
    let data = std::fs::read(file).unwrap();
    let mut rest = data.as_slice();
    let mut inputs = Vec::new();
    while !rest.is_empty() {
        let (bytes, tail) = rest.split_first_chunk::<4>().unwrap();
        let (entry, next) = tail.split_at(u32::from_le_bytes(*bytes) as usize);
        rest = next;
        let count = entry[16] as usize;
        let flags = 17 + 33 * count;
        if entry[flags] == 0 {
            continue;
        }
        let mut h = blake3::Hasher::new();
        for stage in entry[17..flags].chunks_exact(33) {
            h.update(STAGES[stage[0] as usize].as_bytes());
            let digest = blake3::Hash::from_bytes(stage[1..].try_into().unwrap()).to_hex();
            h.update(&digest.as_bytes()[..16]);
        }
        inputs.push((h, &entry[..16], &entry[flags + 1..]));
    }
    assert!(!inputs.is_empty());
    let workers = std::env::var("VICTORY_V2_TEST_WORKERS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, 20);
    let chunk = inputs.len().div_ceil(workers);
    let mut reference = Vec::new();
    for optimized in [false, true, true, false] {
        *pool().lock().unwrap() = Pool::default();
        let mut ids = vec![[0u8; 16]; inputs.len()];
        let start = std::time::Instant::now();
        std::thread::scope(|scope| {
            for (records, output) in inputs.chunks(chunk).zip(ids.chunks_mut(chunk)) {
                scope.spawn(move || {
                    for ((prefix, _, bytes), id) in records.iter().zip(output) {
                        let state = Box::new(GraphicsState::get(bytes).unwrap());
                        let recipe = if optimized {
                            prepare(state)
                        } else {
                            Recipe::Owned(state)
                        };
                        let mut h = prefix.clone();
                        recipe.update_key(&mut h);
                        id.copy_from_slice(&h.finalize().as_bytes()[..16]);
                    }
                });
            }
        });
        let elapsed = start.elapsed();
        if reference.is_empty() {
            reference = ids.clone()
        } else {
            assert_eq!(reference, ids);
        }
        let from_book = ids
            .iter()
            .zip(&inputs)
            .filter(|(id, (_, stored, _))| id.as_slice() == *stored)
            .count();
        let p = pool().lock().unwrap();
        println!(
            "optimized={optimized} graphics={} book_keys_equal={from_book} hits={} states={} charged={} ms={:.3}",
            ids.len(),
            p.hits,
            p.entries.len(),
            p.charged,
            elapsed.as_secs_f64() * 1000.
        );
        assert!(from_book > 0);
    }
}
