use super::*;
use crate::host::{host, transition};
use std::time::Instant;

#[test]
fn omission_classifies_each_selected_pair_once() {
    assert_eq!(list_omission(false, PAIRS - 1), None);
    assert_eq!(list_omission(false, PAIRS), Some(Omission::ListFull));
    assert_eq!(list_omission(true, PAIRS), Some(Omission::AfterResolve));
    for (runs, owner, resolved, done, expected) in [
        (1, 4, true, 4, None),
        (1, 4, true, 3, Some(Omission::Inflight)),
        (0, 0, false, 0, Some(Omission::Unresolved)),
        (0, 0, true, 0, Some(Omission::Unsubmitted)),
        (2, 4, true, 3, Some(Omission::Reexecuted)),
        (2, 4, true, u64::MAX, Some(Omission::DeviceRemoved)),
    ] {
        let rec = Recording {
            runs,
            owner,
            resolved,
            ..Default::default()
        };
        assert_eq!(retirement_omission(&rec, done), expected);
    }
    assert_eq!(result_omission(5, 5, false), None);
    assert_eq!(result_omission(0, 1, false), Some(Omission::ZeroTimestamp));
    assert_eq!(result_omission(2, 0, true), Some(Omission::ZeroTimestamp));
    assert_eq!(
        result_omission(2, 1, true),
        Some(Omission::ReversedTimestamp)
    );
    assert_eq!(result_omission(1, 2, true), Some(Omission::KeyLimit));
}

#[test]
fn selection_covers_each_command_block() {
    for _ in 0..48 {
        assert_eq!((0..PERIOD).filter(|_| selected()).count(), 1);
    }
}

#[test]
#[ignore = "requires a local D3D12 adapter and V4 GPU sampling"]
fn relocation_reads_retired_indirect_argument_only() {
    assert!(enabled());
    let host = crate::host::host().unwrap();
    assert!(GPU.get_or_init(|| Queries::new(host)).is_some());
    for (value, executions, bucket) in [(0u32, 1, 0), (1, 1, 1), (7, 1, 2), (0, 0, 2), (0, 2, 2)] {
        let list = host.new_list().unwrap();
        let buffer = host.uav_buffer(16).unwrap();
        let (seed, mapped) = host.shared_buffer(16).unwrap();
        let before = RELOCATION_OUTCOMES[bucket].load(Relaxed);
        // SAFETY: both resources stay live until the synchronous test submission finishes.
        unsafe {
            mapped.cast::<u32>().write(value);
            list.list.ResourceBarrier(&[crate::host::transition(
                &buffer,
                D3D12_RESOURCE_STATE_COMMON,
                D3D12_RESOURCE_STATE_COPY_DEST,
            )]);
            list.list.CopyBufferRegion(&buffer, 0, &seed, 0, 4);
            list.list.ResourceBarrier(&[crate::host::transition(
                &buffer,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT,
            )]);
        }
        RELOCATION_CANDIDATES.store(0, Relaxed);
        list.sample_relocation_result(&buffer);
        list.close();
        for _ in 0..executions {
            host.execute_sync_internal(&list);
        }
        list.gpu_samples.finish();
        assert_eq!(RELOCATION_OUTCOMES[bucket].load(Relaxed), before + 1);
    }
}

/// Adapter correctness and A/B for the real digest shader with numeric job
/// shapes from the recorded driving frame. The source pixels/bytes are
/// generated, and intervening title rendering is deliberately not reenacted.
#[test]
#[ignore = "local archived numeric shapes and actual D3D12 hardware"]
fn recorded_digest_gpu_sample_cost() {
    assert!(enabled());
    let host = host().expect("D3D12 hardware");
    let adapter = unsafe {
        use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, IDXGIAdapter1, IDXGIFactory4};
        let factory: IDXGIFactory4 = CreateDXGIFactory2(Default::default()).unwrap();
        let adapter: IDXGIAdapter1 = factory
            .EnumAdapterByLuid(host.device.GetAdapterLuid())
            .unwrap();
        adapter.GetDesc1().unwrap()
    };
    let name = String::from_utf16_lossy(&adapter.Description);
    assert!(name.contains("4070 Laptop"), "{name}");
    println!("D3D12 {}", name.trim_end_matches('\0'));
    let shape_file = std::env::var_os("VICTORY_V4_GPU_SHAPES").unwrap();
    let shapes: Vec<u32> = std::fs::read_to_string(shape_file)
        .unwrap()
        .lines()
        .flat_map(|line| {
            line.split_whitespace()
                .step_by(2)
                .map(|v| v.parse::<u32>().unwrap())
        })
        .collect();
    assert_eq!(shapes.len(), 315);
    const PIECES: u32 = 2784;
    const BIG_BYTES: u64 = PIECES as u64 * 65536;
    let work = host.make_card_work().unwrap();
    let list = host.new_list().unwrap();
    let src = host.uav_buffer(BIG_BYTES).unwrap();
    let digests = host
        .uav_buffer(16 * (6 * u64::from(PIECES) + shapes.len() as u64))
        .unwrap();
    let flags = host
        .uav_buffer(4 * (6 * u64::from(PIECES) + shapes.len() as u64))
        .unwrap();
    let (seed, mapped) = host.shared_buffer(65536).unwrap();
    // SAFETY: these CPU bytes are initialized before the list uses them.
    for i in 0..65536 {
        unsafe { mapped.add(i).write((i.wrapping_mul(13) ^ (i >> 5)) as u8) };
    }
    unsafe {
        for i in 0..PIECES {
            list.list
                .CopyBufferRegion(&src, u64::from(i) * 65536, &seed, 0, 65536);
        }
    }
    list.close();
    host.execute_sync_internal(&list);
    let mut timer: Option<ID3D12QueryHeap> = None;
    let checked_bytes = 16 * (6 * PIECES as usize + shapes.len());
    let landing = host.read_back_buffer(256 + checked_bytes as u64).unwrap();
    let mut mapped = std::ptr::null_mut();
    unsafe {
        host.device
            .CreateQueryHeap(
                &D3D12_QUERY_HEAP_DESC {
                    Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                    Count: 3,
                    NodeMask: 0,
                },
                &mut timer,
            )
            .unwrap();
        landing.Map(0, None, Some(&mut mapped)).unwrap();
    }
    let timer = timer.unwrap();
    let hz = unsafe { host.queue.GetTimestampFrequency().unwrap() } as f64;
    let addresses = unsafe {
        [
            src.GetGPUVirtualAddress(),
            digests.GetGPUVirtualAddress(),
            flags.GetGPUVirtualAddress(),
        ]
    };
    let mut expected = None;
    let mut records = [Vec::new(), Vec::new()];
    let mut measured_rows = 0;
    for pair in 0..10 {
        for pass in 0..2 {
            let arm = (pair & 1) ^ pass;
            list.reset();
            unsafe {
                list.list.SetComputeRootSignature(&work.root);
                list.list.SetPipelineState(&work.pso);
                list.list.SetComputeRootShaderResourceView(1, addresses[0]);
                list.list.EndQuery(&timer, D3D12_QUERY_TYPE_TIMESTAMP, 0);
            }
            let start = Instant::now();
            let run = |size: u32, groups: u32, offset: u64, label: &'static str| unsafe {
                list.list
                    .SetComputeRootUnorderedAccessView(2, addresses[1] + offset * 16);
                list.list
                    .SetComputeRootUnorderedAccessView(3, addresses[2] + offset * 4);
                let constants = [0, 0, size, groups, 0, 0];
                list.list
                    .SetComputeRoot32BitConstants(0, 6, constants.as_ptr().cast(), 0);
                let work = || list.list.Dispatch(groups, 1, 1);
                if arm == 1 {
                    list.gpu_operation("host_page_digest", || (0, label.to_owned()), work);
                } else {
                    work();
                }
            };
            for n in 0..6 {
                run(
                    BIG_BYTES as u32,
                    PIECES,
                    u64::from(PIECES) * n,
                    "CARD_COMPARE full",
                );
            }
            unsafe {
                list.list.EndQuery(&timer, D3D12_QUERY_TYPE_TIMESTAMP, 1);
            }
            for (i, &len) in shapes.iter().enumerate() {
                run(
                    len.div_ceil(16) * 16,
                    1,
                    6 * u64::from(PIECES) + i as u64,
                    "CARD_COMPARE one piece",
                );
            }
            let cpu_us = start.elapsed().as_secs_f64() * 1e6;
            unsafe {
                list.list.EndQuery(&timer, D3D12_QUERY_TYPE_TIMESTAMP, 2);
                list.list
                    .ResolveQueryData(&timer, D3D12_QUERY_TYPE_TIMESTAMP, 0, 3, &landing, 0);
                list.list.ResourceBarrier(&[transition(
                    &digests,
                    D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                )]);
                list.list
                    .CopyBufferRegion(&landing, 256, &digests, 0, checked_bytes as u64);
            }
            list.close();
            host.execute_sync_internal(&list);
            let ticks = unsafe { std::slice::from_raw_parts(mapped.cast::<u64>(), 3) };
            assert!(ticks[2] >= ticks[1] && ticks[1] > ticks[0]);
            let digest =
                unsafe { std::slice::from_raw_parts(mapped.cast::<u8>().add(256), checked_bytes) };
            assert!(digest.chunks_exact(16).all(|d| d.iter().any(|&x| x != 0)));
            let digest = blake3::hash(digest);
            assert_eq!(&digest, expected.get_or_insert(digest));
            let values = [
                1e3 * (ticks[1] - ticks[0]) as f64 / hz,
                1e3 * (ticks[2] - ticks[1]) as f64 / hz,
                cpu_us,
            ];
            if pair >= 2 {
                records[arm].push(values);
            }
            list.gpu_samples.finish();
            let rows = std::mem::take(&mut *ROWS.lock().unwrap());
            let samples: u64 = rows.values().map(|r| r.count).sum();
            if arm == 0 {
                assert_eq!(samples, 0);
            } else {
                assert!((1..=4).contains(&samples));
                measured_rows += samples;
            }
            println!(
                "pair={pair} arm={arm} large_ms={:.6} small_ms={:.6} cpu_record_us={:.3} attributed={samples}",
                values[0], values[1], values[2]
            );
        }
    }
    println!(
        "retired {measured_rows} actual command pairs; same {checked_bytes} digest bytes on every arm"
    );
    for (arm, rows) in records.iter().enumerate() {
        let median = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            (v[v.len() / 2 - 1] + v[v.len() / 2]) * 0.5
        };
        println!(
            "median arm={arm} full_ms={:.6} one_piece_ms={:.6} whole_ms={:.6} cpu_record_us={:.3}",
            median(rows.iter().map(|v| v[0]).collect()),
            median(rows.iter().map(|v| v[1]).collect()),
            median(rows.iter().map(|v| v[0] + v[1]).collect()),
            median(rows.iter().map(|v| v[2]).collect())
        );
    }
    for executions in [0, 2] {
        list.reset();
        let reason = if executions == 0 {
            Omission::Unsubmitted
        } else {
            Omission::Reexecuted
        };
        let counter = &OMITTED[reason as usize];
        let omitted = counter.load(Relaxed);
        list.gpu_samples.measured_operation(
            &list.list,
            "copy",
            || (0, "lifetime probe".to_string()),
            || unsafe { list.list.CopyBufferRegion(&landing, 0, &seed, 0, 16) },
        );
        list.close();
        for _ in 0..executions {
            host.execute_sync_internal(&list);
        }
        list.reset();
        assert!(ROWS.lock().unwrap().is_empty());
        assert_eq!(counter.load(Relaxed), omitted + 1);
        list.close();
    }
    let (submissions, gaps, busy) = crate::host::spans::test_sparse_retired();
    assert!(
        submissions >= 2 && gaps >= 1 && busy > 0,
        "{submissions} {gaps} {busy}"
    );
    println!(
        "queue envelopes retired={submissions} confirmed adjacent gaps={gaps}; discarded abandoned and doubly-executed query recordings"
    );
    unsafe {
        landing.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
    }
}
