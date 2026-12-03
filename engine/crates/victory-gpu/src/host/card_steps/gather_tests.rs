use super::*;

#[test]
fn gather_preserves_simultaneous_reads_padding_and_levels() {
    let host = host().expect("D3D12 device");
    let (src, data) = host.shared_buffer(4096).unwrap();
    let original: Vec<u8> = (0..4096).map(|i| ((i * 37) ^ (i >> 4)) as u8).collect();
    let own = host.own_list().unwrap();
    let scratch = &own.between;
    let (init, mapped) = host.upload_buffer(4096).unwrap();
    let (out, result) = host.shared_buffer(4096).unwrap();
    unsafe {
        std::ptr::copy_nonoverlapping(original.as_ptr(), data, original.len());
        std::ptr::write_bytes(mapped, 0xca, 4096);
    }
    let setup = host.new_list().unwrap();
    unsafe {
        setup.list.CopyBufferRegion(scratch, 0, &init, 0, 4096);
    }
    setup.close();
    host.execute(&[&setup]);
    let reads: Vec<_> = (0..64).map(|i| (&src, i * 32, i * 32, 12)).collect();
    // Overwrite a source slice from another source slice, then read the new
    // value in the next dependency level on the SAME list.
    let plan = gather::prepare(host, &own.list, scratch, &reads).unwrap();
    record(
        true,
        &own.list.list,
        scratch,
        &reads,
        &[(&src, 32, 0, 12)],
        Some(&plan),
    );
    let later: Vec<_> = (0..64).map(|i| (&src, i * 32, 2048 + i * 32, 12)).collect();
    let plan = gather::prepare(host, &own.list, scratch, &later).unwrap();
    record(false, &own.list.list, scratch, &later, &[], Some(&plan));
    own.list.close();
    let fetch = host.new_list().unwrap();
    unsafe {
        fetch.list.CopyBufferRegion(&out, 0, scratch, 0, 4096);
    }
    fetch.close();
    host.execute(&[&own.list, &fetch]);
    let mut expected = vec![0xca; 4096];
    for i in 0..64 {
        let at = i * 32;
        expected[at..at + 12].copy_from_slice(&original[at..at + 12]);
        let from = if i == 1 { 0 } else { at };
        expected[2048 + at..2048 + at + 12].copy_from_slice(&original[from..from + 12]);
    }
    assert_eq!(
        unsafe { std::slice::from_raw_parts(result, 4096) },
        expected
    );
    let mut changed = original.clone();
    changed[32..44].copy_from_slice(&original[..12]);
    assert_eq!(unsafe { std::slice::from_raw_parts(data, 4096) }, changed);
    let other = host.new_list().unwrap();
    let invalid =
        |inputs: &[gather::Region<'_>]| gather::prepare(host, &other, scratch, inputs).is_none();
    assert!(invalid(&reads[..12]));
    for region in [
        (&src, 1, 0, 12),
        (&src, 0, 2, 12),
        (&src, 0, 0, 11),
        (&src, 4092, 0, 12),
        (&src, 0, 0, u64::MAX),
        (&src, 0, 32, 12),
        (scratch, 0, 0, 12),
    ] {
        let mut bad = reads.clone();
        bad[0] = region;
        assert!(invalid(&bad));
    }
    other.close();
    assert_eq!(host.log_messages(), None);
}

/// Run explicitly with a local numeric copy layout. Measures only the
/// recorded GPU read phases, with synthetic contents, on this adapter.
#[test]
#[ignore]
fn time_archived_gather_layout() {
    use std::collections::BTreeMap;
    let host = host().expect("D3D12 device");
    assert!(!host.software, "requires the hardware adapter");
    let path = std::env::var("MAX_GATHER_LAYOUT").expect("numeric copy layout");
    let source = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    let mut sizes = BTreeMap::<u64, u64>::new();
    let groups: Vec<Vec<[u64; 4]>> = source
        .trim()
        .split("\n\n")
        .map(|section| {
            section
                .lines()
                .map(|row| {
                    let v: Vec<u64> = row.split_whitespace().map(|v| v.parse().unwrap()).collect();
                    let [id, src, dst, len]: [u64; 4] = v.try_into().unwrap();
                    let size = sizes.entry(id).or_default();
                    *size = (*size).max(src + len);
                    [id, src, dst, len]
                })
                .collect()
        })
        .collect();
    let mut sources = BTreeMap::new();
    for (&id, &size) in &sizes {
        let gpu = host.uav_buffer(size.max(4)).unwrap();
        let (upload, mapped) = host.upload_buffer(size).unwrap();
        // Numeric payload does not come from the recording. Neighboring bytes
        // and source resources are distinguishable; initialize every source.
        let bytes = unsafe { std::slice::from_raw_parts_mut(mapped, size as usize) };
        for (n, b) in bytes.iter_mut().enumerate() {
            *b = (n ^ (n >> 8) ^ (n >> 16) ^ id as usize) as u8;
        }
        let list = host.new_list().unwrap();
        unsafe {
            list.list.CopyBufferRegion(&gpu, 0, &upload, 0, size);
        }
        list.close();
        host.execute(&[&list]);
        sources.insert(id, gpu);
    }
    let targets: Vec<_> = groups
        .iter()
        .map(|rs| {
            host.uav_buffer(rs.iter().map(|r| r[2] + r[3]).max().unwrap())
                .unwrap()
        })
        .collect();
    let reads: Vec<Vec<_>> = groups
        .iter()
        .map(|rs| {
            rs.iter()
                .map(|&[id, src, dst, len]| (&sources[&id], src, dst, len))
                .collect()
        })
        .collect();
    let mut stamps = None;
    unsafe {
        host.device
            .CreateQueryHeap(
                &D3D12_QUERY_HEAP_DESC {
                    Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                    Count: 2,
                    NodeMask: 0,
                },
                &mut stamps,
            )
            .unwrap();
    }
    let stamps: ID3D12QueryHeap = stamps.unwrap();
    let (timings, ticks) = host.shared_buffer(16).unwrap();
    let hz = unsafe { host.queue.GetTimestampFrequency().unwrap() } as f64;
    let list = host.new_list().unwrap();
    list.close();
    let mut eligible = 0;
    let mut runs = 0;
    let mut cpu = [Vec::new(), Vec::new()];
    let mut gpu = [Vec::new(), Vec::new()];
    let mut fenced = [Vec::new(), Vec::new()];
    for cycle in 0..22 {
        for step in 0..2 {
            let arm = (cycle + step) % 2;
            list.reset();
            unsafe {
                list.list.EndQuery(&stamps, D3D12_QUERY_TYPE_TIMESTAMP, 0);
            }
            let start = std::time::Instant::now();
            for (target, rs) in targets.iter().zip(&reads) {
                let plan = if arm == 1 {
                    gather::prepare(host, &list, target, rs)
                } else {
                    None
                };
                if cycle == 0 && plan.is_some() {
                    eligible += rs.len();
                    runs += rs.chunk_by(|a, b| a.0.as_raw() == b.0.as_raw()).count();
                }
                record(true, &list.list, target, rs, &[], plan.as_ref());
            }
            let cpu_ms = start.elapsed().as_secs_f64() * 1000.;
            unsafe {
                list.list.EndQuery(&stamps, D3D12_QUERY_TYPE_TIMESTAMP, 1);
                list.list
                    .ResolveQueryData(&stamps, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &timings, 0);
            }
            list.close();
            host.execute(&[&list]);
            let fenced_ms = start.elapsed().as_secs_f64() * 1000.;
            let ns = unsafe { std::slice::from_raw_parts(ticks.cast::<u64>(), 2) };
            assert!(ns[1] > ns[0]);
            if cycle >= 2 {
                cpu[arm].push(cpu_ms);
                gpu[arm].push((ns[1] - ns[0]) as f64 * 1000. / hz);
                fenced[arm].push(fenced_ms);
            }
            if cycle == 0 {
                for ((target, rs), layout) in targets.iter().zip(&reads).zip(&groups) {
                    let size = rs.iter().map(|r| r.2 + r.3).max().unwrap();
                    let (out, mapped) = host.shared_buffer(size).unwrap();
                    let fetch = host.new_list().unwrap();
                    unsafe {
                        fetch.list.CopyBufferRegion(&out, 0, target, 0, size);
                    }
                    fetch.close();
                    host.execute(&[&fetch]);
                    let bytes = unsafe { std::slice::from_raw_parts(mapped, size as usize) };
                    for &[id, src, dst, len] in layout {
                        for n in 0..len {
                            let k = src + n;
                            assert_eq!(
                                bytes[(dst + n) as usize],
                                (k ^ (k >> 8) ^ (k >> 16) ^ id) as u8
                            );
                        }
                    }
                }
            }
        }
    }
    assert!(eligible > 0);
    println!("gather archive: {eligible} eligible copies in {runs} dispatches");
    println!(
        "cpu recording ms A/B = {cpu:?}\nGPU timestamps ms A/B = {gpu:?}\nfenced wall ms A/B = {fenced:?}"
    );
    for (kind, arrays) in [("cpu", cpu), ("gpu", gpu), ("fenced", fenced)] {
        for (arm, mut data) in arrays.into_iter().enumerate() {
            data.sort_by(f64::total_cmp);
            println!(
                "gather {kind} arm={arm} median={:.5} p95={:.5}",
                (data[9] + data[10]) / 2.,
                data[18]
            );
        }
    }
    assert_eq!(host.log_messages(), None);
}
