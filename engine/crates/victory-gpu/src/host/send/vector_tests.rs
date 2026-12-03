use super::*;
use crate::shadow::UploadRanges;

fn source(len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i.wrapping_mul(151) ^ (i >> 8) ^ (i >> 17)) as u8)
        .collect()
}

fn shadow(src: &mut [u8], runs: Vec<(usize, usize)>) -> crate::shadow::DirtyUpload {
    (
        Shadow::unbacked(0, src.as_mut_ptr(), src.len() as u64, false),
        UploadRanges::Owned(runs),
    )
}

fn decode(own: &Own, index: usize, target: &mut [u8]) {
    let copy = &own.copies[index];
    let from = own.memory.data as *const u8;
    for &(to, at, len) in &copy.runs {
        target[to..to + len]
            .copy_from_slice(unsafe { std::slice::from_raw_parts(from.add(at as usize), len) });
    }
    let mut pos = copy.pairs.0 as usize;
    let groups = copy.vector.map_or([0, 0, copy.pairs.1 as usize], |c| {
        [c.quads, c.doubles, c.singles]
    });
    for (count, words) in groups.into_iter().zip([4, 2, 1]) {
        for _ in 0..count {
            let offset = unsafe { from.add(pos).cast::<u32>().read_unaligned() } as usize;
            pos += 4;
            target[offset..offset + words * 4]
                .copy_from_slice(unsafe { std::slice::from_raw_parts(from.add(pos), words * 4) });
            pos += words * 4;
        }
    }
}

#[test]
fn vector_upload_preserves_worker_boundaries_and_unchanged_bytes() {
    let h = host().expect("D3D12 host");
    let mut ranges = vec![(1, 14), (19, 19 + 513), (640, 896)];
    let mut at = 1024;
    // All short lengths, odd/even offsets, mixed scalar/bulk copies, multiple workers.
    for i in 0..8197 {
        let n = 4 * (1 + i % 64);
        ranges.push((at, at + n));
        at += n + 4;
    }
    let mut src = source(at + 16);
    let mut target = vec![0xa5; src.len()];
    for &(a, b) in &ranges {
        target[a..b].copy_from_slice(&src[a..b]);
    }
    let dirty = [shadow(&mut src, ranges)];
    for vector in [false, true] {
        let upload = take_with_policy(h, &dirty, vector).unwrap();
        assert_eq!(upload.copies[0].vector.is_some(), vector);
        let mut actual = vec![0xa5; src.len()];
        decode(&upload, 0, &mut actual);
        assert!(actual == target);
        give_back(upload.memory());
    }
    let dense = Counts {
        quads: 256,
        ..Default::default()
    };
    assert!(dense.worthwhile(0));
    assert!(!dense.worthwhile(u32::MAX as u64 - dense.bytes() as u64 + 1));
    assert!(
        !Counts {
            singles: 2048,
            ..Default::default()
        }
        .worthwhile(0)
    );
}

#[test]
#[ignore = "requires VICTORY_V4_SCATTER_SHAPES numeric driving fixture and a D3D12 adapter"]
fn vector_upload_archived_production_workers() {
    let path = std::env::var_os("VICTORY_V4_SCATTER_SHAPES").expect("fixture");
    let data = std::fs::read(path).unwrap();
    let mut offsets = data
        .chunks_exact(4)
        .map(|s| u32::from_le_bytes(s.try_into().unwrap()) as usize);
    let mut groups = Vec::new();
    let mut extent = 0;
    while let Some(n) = offsets.next() {
        let mut ranges = Vec::<(usize, usize)>::new();
        let mut origin = None;
        for _ in 0..n {
            let offset = offsets.next().unwrap();
            let a = offset - *origin.get_or_insert(offset & !255);
            extent = extent.max(a + 4);
            if let Some(last) = ranges.last_mut()
                && last.1 == a
            {
                last.1 += 4;
            } else {
                ranges.push((a, a + 4));
            }
        }
        assert!(ranges.iter().all(|&(a, b)| short(a, b - a)));
        groups.push(ranges);
    }
    let mut src = source(extent);
    let dirty: Vec<_> = groups
        .into_iter()
        .map(|ranges| shadow(&mut src, ranges))
        .collect();
    assert_eq!(dirty.len(), 58);
    let h = host().expect("D3D12 host");
    // No command recording or GPU execution is in these wall times.
    for separate in [false, true] {
        let mut timings = [Vec::new(), Vec::new()];
        for turn in 0..28 {
            for arm in [turn % 2, 1 - turn % 2] {
                let start = std::time::Instant::now();
                let mut vector_count = 0;
                for group in dirty.chunks(if separate { 1 } else { dirty.len() }) {
                    let upload = take_with_policy(h, group, arm == 1).unwrap();
                    vector_count += upload.copies.iter().filter(|c| c.vector.is_some()).count();
                    give_back(upload.memory());
                }
                let elapsed = start.elapsed().as_secs_f64() * 1e3;
                assert_eq!(vector_count, if arm == 1 { 5 } else { 0 });
                if turn >= 4 {
                    timings[arm].push(elapsed);
                }
            }
        }
        for (arm, mut times) in timings.into_iter().enumerate() {
            times.sort_by(f64::total_cmp);
            eprintln!(
                "scatter capture CPU worker wall separate_resources={separate} vector={arm} samples=24 median_ms={:.4} p95_ms={:.4}",
                (times[11] + times[12]) * 0.5,
                times[22]
            );
        }
    }
}
