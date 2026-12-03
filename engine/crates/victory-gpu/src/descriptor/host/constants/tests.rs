use super::*;
use crate::descriptor::{self, Heap, HeapDesc, SHADER_HEAPS, SHADER_VISIBLE};
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};
use windows::core::Interface;

fn registered_heap(count: u32, force_small_twin_range: bool) -> Box<Heap> {
    let mut actual = HostHeap::new(false, count).unwrap();
    if force_small_twin_range && actual.raw == 0 {
        // The laptop cannot allocate the engine's four-million-slot heap.
        // Exercise the same raw twin branch with a separate small range.
        actual.raw = count;
        assert!(unsafe { actual.heap.GetDesc() }.NumDescriptors >= 2 * count);
        actual.twins = (0..count)
            .map(|_| std::sync::atomic::AtomicBool::new(false))
            .collect();
    }
    let h = Box::new(Heap {
        object: crate::object::Object::new(&descriptor::FUNCTIONS),
        desc: HeapDesc {
            kind: 0,
            count,
            flags: SHADER_VISIBLE,
            nodes: 0,
        },
        start: 0x0010_0000,
        memory: None,
        host: std::sync::OnceLock::from(Some(actual)),
        pending: Default::default(),
        written: None,
    });
    SHADER_HEAPS.write().unwrap().push((
        h.start,
        h.start + u64::from(count) * 32,
        &*h as *const _ as usize,
    ));
    h
}

#[test]
#[ignore = "explicit RTX test with VICTORY_MAX_V2_SLOT_BATCH=1"]
fn slot_batch_reads_exact_values_and_retires_replaced_resources() {
    for mirrors in [false, true] {
        check_reads(mirrors);
    }
}

fn check_reads(mirrors: bool) {
    assert!(descriptor::batch_submission_constants());
    let host = crate::host::host().unwrap();
    let title = registered_heap(512, mirrors);
    let heap = title.host().unwrap();
    let addr = &*title as *const _ as usize;
    let (old, _) = host.upload_buffer(65536).unwrap();
    let (new, ptr) = host.upload_buffer(65536).unwrap();
    for i in 0..16384 {
        unsafe {
            (ptr as *mut u32)
                .add(i)
                .write((i as u32).wrapping_mul(123456789) ^ 0xc71c2b1a)
        };
    }
    let mut expected = BTreeMap::new();
    for buffer in [&old, &new] {
        let mut ops = Vec::new();
        let gpu = unsafe { buffer.GetGPUVirtualAddress() };
        for index in 0..188 {
            let at = (index % 21) * 256;
            let size = if index % 2 == 0 { 128 } else { 320 };
            ops.push((addr, index, gpu + u64::from(at), size));
            expected.insert(index, (at, constant_bytes(size)));
        }
        // Repeated destination in chunk two. Always keep the final assignment.
        ops.push((addr, 180, gpu + 32768, 256));
        expected.insert(180, (32768, 256));
        host.replay_constant_slots(buffer.clone(), ops, 1, true);
    }
    assert_eq!(heap.kept_in(0).unwrap().as_raw(), new.as_raw());
    let code = crate::host::compile(r#"
        cbuffer C : register(b0) { uint constantValue; };
        ByteAddressBuffer raw : register(t0);
        RWByteAddressBuffer result : register(u0);
        cbuffer Params : register(b1) { uint dest; };
        [RootSignature("DescriptorTable(CBV(b0)), DescriptorTable(SRV(t0)), UAV(u0), RootConstants(num32BitConstants=1,b1)")]
        [numthreads(1,1,1)] void main() {
            uint bytes; raw.GetDimensions(bytes); result.Store3(dest, uint3(constantValue,raw.Load(12),bytes));
        }
    "#, windows::core::s!("main"), windows::core::s!("cs_5_1")).unwrap();
    if heap.raw == 0 {
        heap.raw_at(400, &new, 0, 256);
    }
    let out = host.uav_buffer(4096).unwrap();
    let (read, mapped) = host.shared_buffer(4096).unwrap();
    let list = host.new_list().unwrap();
    unsafe {
        let root: ID3D12RootSignature = host.device.CreateRootSignature(0, &code).unwrap();
        let pso: ID3D12PipelineState = host
            .device
            .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: code.as_ptr().cast(),
                    BytecodeLength: code.len(),
                },
                ..Default::default()
            })
            .unwrap();
        let l = &list.list;
        l.SetDescriptorHeaps(&[Some(heap.heap.clone())]);
        l.SetComputeRootSignature(&root);
        l.SetPipelineState(&pso);
        l.SetComputeRootUnorderedAccessView(2, out.GetGPUVirtualAddress());
        l.ResourceBarrier(&[crate::host::transition(
            &out,
            D3D12_RESOURCE_STATE_COMMON,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        )]);
        for &i in expected.keys() {
            l.SetComputeRootDescriptorTable(0, heap.gpu_handle(i));
            l.SetComputeRootDescriptorTable(
                1,
                heap.gpu_handle(if heap.raw == 0 { 400 } else { heap.raw + i }),
            );
            l.SetComputeRoot32BitConstant(3, 12 * i, 0);
            l.Dispatch(1, 1, 1);
        }
        l.ResourceBarrier(&[crate::host::transition(
            &out,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        l.CopyBufferRegion(&read, 0, &out, 0, 4096);
        list.close();
        host.execute(&[&list]);
        for (&i, &(at, bytes)) in &expected {
            for (word, delta) in [0usize, 12].into_iter().enumerate() {
                let base = if word == 1 && heap.raw == 0 {
                    0
                } else {
                    at as usize
                };
                assert_eq!(
                    (mapped as *const u32).add(i as usize * 3 + word).read(),
                    (ptr.add(base + delta) as *const u32).read()
                );
            }
            assert_eq!(
                (mapped as *const u32).add(i as usize * 3 + 2).read(),
                if heap.raw == 0 { 256 } else { bytes }
            );
        }
    }
    assert_eq!(host.log_messages(), None);
}

#[test]
#[ignore = "requires metadata-only VICTORY_TEST_SLOT_LAYOUT from an archived driving frame"]
fn slot_batch_archived_frame_cpu_time() {
    type Record = (usize, u32, u64, u32);
    let text =
        std::fs::read_to_string(std::env::var_os("VICTORY_TEST_SLOT_LAYOUT").unwrap()).unwrap();
    let rows: Vec<[u64; 6]> = text
        .lines()
        .map(|s| {
            s.split_whitespace()
                .map(|v| v.parse().unwrap())
                .collect::<Vec<_>>()
                .try_into()
                .unwrap()
        })
        .collect();
    let min = rows.iter().map(|r| r[2]).min().unwrap() & !15;
    let count = rows.iter().map(|r| r[2] - min + 1).max().unwrap() as u32;
    let host = crate::host::host().unwrap();
    let title = registered_heap(count, false);
    let mut shapes: BTreeMap<(u64, u64), Vec<Record>> = BTreeMap::new();
    let mut buffers = HashMap::new();
    for [sid, _, index, res, offset, size] in rows {
        let buffer = buffers
            .entry(res)
            .or_insert_with(|| host.uav_buffer(1 << 20).unwrap());
        assert!(size + offset <= 1 << 20);
        let gpu = unsafe { buffer.GetGPUVirtualAddress() };
        shapes.entry((sid, res)).or_default().push((
            &*title as *const _ as usize,
            (index - min) as u32,
            gpu + offset,
            size as u32,
        ));
    }
    assert!(descriptor::batch_submission_constants());
    let held = title.host().unwrap();
    let scratch = host.uav_buffer(1 << 20).unwrap();
    let scratch_va = unsafe { scratch.GetGPUVirtualAddress() };
    let mut ms = [Vec::new(), Vec::new()];
    for pair in 0..14 {
        for arm in [pair % 2, 1 - pair % 2] {
            let mut took = Duration::ZERO;
            for (&(_, res), ops) in &shapes {
                let input = ops.clone();
                let parts = if ops.len() < 256 { 1 } else { 4 };
                let buffer = buffers[&res].clone();
                // List recording initially binds scratch, then submission
                // replaces it with the staged buffer. Reconstruct those
                // prior bindings outside the timed part of both arms.
                let va = unsafe { buffer.GetGPUVirtualAddress() };
                let before: Vec<_> = input
                    .iter()
                    .map(|&(_, i, g, n)| (i, scratch_va + (g - va), n))
                    .collect();
                held.constant_at_batch(&scratch, &before);
                let start = Instant::now();
                host.replay_constant_slots(buffer, input, parts, arm == 1);
                took += start.elapsed();
            }
            if pair >= 2 {
                ms[arm].push(took.as_secs_f64() * 1000.);
            }
        }
    }
    println!(
        "archived {} slots in {} submission/source groups; timings ms stock/V2 {ms:?}",
        shapes.values().map(Vec::len).sum::<usize>(),
        shapes.len()
    );
    for vals in &mut ms {
        vals.sort_by(f64::total_cmp);
    }
    println!(
        "upper medians stock {:.4} ms; V2 {:.4} ms",
        ms[0][6], ms[1][6]
    );
}
