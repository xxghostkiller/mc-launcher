use super::*;
use windows::Win32::Graphics::Dxgi::Common::*;

fn desc(width: u64, height: u32) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: width,
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_R32_UINT,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        ..Default::default()
    }
}

#[test]
fn direct_reinterpret_requires_compatible_subresources() {
    let src = desc(128, 4);
    let dst = D3D12_RESOURCE_DESC {
        Format: DXGI_FORMAT_R9G9B9E5_SHAREDEXP,
        ..src
    };
    assert!(direct_alias_shape(&src, &dst));
    for other in [
        D3D12_RESOURCE_DESC { Width: 64, ..dst },
        D3D12_RESOURCE_DESC {
            MipLevels: 2,
            ..dst
        },
        D3D12_RESOURCE_DESC {
            DepthOrArraySize: 2,
            ..dst
        },
        D3D12_RESOURCE_DESC {
            Format: DXGI_FORMAT_R32_FLOAT,
            ..dst
        },
        D3D12_RESOURCE_DESC {
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 4,
                Quality: 0,
            },
            ..dst
        },
        D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE3D,
            ..dst
        },
    ] {
        assert!(!direct_alias_shape(&src, &other));
    }
    assert!(!direct_alias_shape(&dst, &src));
}

#[test]
fn a_partial_guest_alias_does_not_select_the_whole_resource_path() {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc,
    };
    // The synthetic guest resources are retained in texture_at's table for this test process.
    let guest = unsafe {
        VirtualAlloc(
            std::ptr::null(),
            192 << 10,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        )
    } as u64;
    assert_ne!(guest, 0);
    let mut shape = [3u32, 0, 0, 0, 256, 0, 128, 0x1_0001, 42, 1, 0, 0x105, 4, 0];
    let rt = crate::resource::texture_at(guest, &shape).unwrap();
    shape[8] = 67;
    shape[12] = 0;
    let whole = crate::resource::texture_at(guest, &shape).unwrap();
    assert_eq!(crate::resource::alias_of(whole), Some(rt));
    let part = crate::resource::texture_at(guest + (64 << 10), &shape).unwrap();
    assert!(crate::resource::alias_of(part).is_none());
    shape[4] = 64;
    let narrow = crate::resource::texture_at(guest, &shape).unwrap();
    assert!(crate::resource::alias_of(narrow).is_none());
}

fn sub(resource: &ID3D12Resource, index: usize) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        pResource: unsafe { std::mem::transmute_copy(resource) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            SubresourceIndex: index as u32,
        },
    }
}

fn rows(
    resource: &ID3D12Resource,
    foot: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        pResource: unsafe { std::mem::transmute_copy(resource) },
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            PlacedFootprint: foot,
        },
    }
}

fn footprints(
    host: &crate::host::Host,
    d: &D3D12_RESOURCE_DESC,
) -> (Vec<D3D12_PLACED_SUBRESOURCE_FOOTPRINT>, u64) {
    let arrays = if d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D {
        1
    } else {
        u32::from(d.DepthOrArraySize)
    };
    let count = u32::from(d.MipLevels) * arrays;
    let mut result = vec![Default::default(); count as usize];
    let mut bytes = 0;
    unsafe {
        host.device.GetCopyableFootprints(
            d,
            0,
            count,
            0,
            Some(result.as_mut_ptr()),
            None,
            None,
            Some(&mut bytes),
        );
    }
    (result, bytes)
}

struct Pair {
    source: ID3D12Resource,
    dest: ID3D12Resource,
    through: Through,
    bytes: u64,
    seed: u32,
}

fn content(seed: u32, offset: usize) -> u8 {
    let n = seed.wrapping_add((offset as u32).wrapping_mul(0x9e37_79b1));
    (n ^ (n >> 15) ^ (n >> 24)) as u8
}

impl Pair {
    fn new(host: &crate::host::Host, list: &HostList, shape: &[u32]) -> Self {
        let src = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION(shape[2] as i32),
            DepthOrArraySize: shape[5] as u16,
            MipLevels: shape[6] as u16,
            Flags: D3D12_RESOURCE_FLAGS(shape[7] as i32),
            ..desc(shape[3].into(), shape[4])
        };
        let dst = D3D12_RESOURCE_DESC {
            Format: DXGI_FORMAT_R9G9B9E5_SHAREDEXP,
            Flags: D3D12_RESOURCE_FLAGS(shape[8] as i32),
            ..src
        };
        assert!(direct_alias_shape(&src, &dst));
        let make = |d: &D3D12_RESOURCE_DESC| -> ID3D12Resource {
            let mut resource = None;
            unsafe {
                host.device
                    .CreateCommittedResource(
                        &D3D12_HEAP_PROPERTIES {
                            Type: D3D12_HEAP_TYPE_DEFAULT,
                            ..Default::default()
                        },
                        D3D12_HEAP_FLAG_NONE,
                        d,
                        D3D12_RESOURCE_STATE_COPY_DEST,
                        None,
                        &mut resource,
                    )
                    .unwrap();
            }
            resource.unwrap()
        };
        let source = make(&src);
        let dest = make(&dst);
        let (src_foot, bytes) = footprints(host, &src);
        let (dst_foot, dst_bytes) = footprints(host, &dst);
        assert_eq!(bytes, dst_bytes);
        let (upload, ptr) = host.upload_buffer(bytes).unwrap();
        let seed = shape[0];
        unsafe {
            for (i, b) in std::slice::from_raw_parts_mut(ptr, bytes as usize)
                .iter_mut()
                .enumerate()
            {
                *b = content(seed, i);
            }
            for (i, foot) in src_foot.iter().enumerate() {
                list.list
                    .CopyTextureRegion(&sub(&source, i), 0, 0, 0, &rows(&upload, *foot), None);
            }
            list.list.ResourceBarrier(&[crate::host::transition(
                &source,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            )]);
        }
        list.keep(&upload);
        let through = Through {
            buffer: host.uav_buffer(bytes).unwrap(),
            parts: src_foot.into_iter().zip(dst_foot).collect(),
        };
        Self {
            source,
            dest,
            through,
            bytes,
            seed,
        }
    }

    fn verify(&self, host: &crate::host::Host, list: &HostList) {
        let back = host.read_back_buffer(self.bytes).unwrap();
        list.reset();
        unsafe {
            list.list.ResourceBarrier(&[crate::host::transition(
                &self.dest,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            )]);
            for (i, (_, foot)) in self.through.parts.iter().enumerate() {
                list.list.CopyTextureRegion(
                    &rows(&back, *foot),
                    0,
                    0,
                    0,
                    &sub(&self.dest, i),
                    None,
                );
            }
            list.list.ResourceBarrier(&[crate::host::transition(
                &self.dest,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
                D3D12_RESOURCE_STATE_COPY_DEST,
            )]);
        }
        list.close();
        host.execute_sync_internal(list);
        unsafe {
            let mut p = std::ptr::null_mut();
            back.Map(0, None, Some(&mut p)).unwrap();
            let result = std::slice::from_raw_parts(p.cast::<u8>(), self.bytes as usize);
            for (_, placed) in &self.through.parts {
                let f = placed.Footprint;
                for row in 0..(f.Height * f.Depth) as usize {
                    let begin = placed.Offset as usize + row * f.RowPitch as usize;
                    for (i, &b) in result[begin..begin + f.Width as usize * 4]
                        .iter()
                        .enumerate()
                    {
                        assert_eq!(
                            b,
                            content(self.seed, begin + i),
                            "wrong packed bit pattern at offset {}",
                            begin + i
                        );
                    }
                }
            }
            back.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
        }
    }

    fn clear_destination(&self, host: &crate::host::Host, list: &HostList) {
        let (blank, p) = host.upload_buffer(self.bytes).unwrap();
        unsafe {
            p.write_bytes(0xe3, self.bytes as usize);
            for (i, (_, foot)) in self.through.parts.iter().enumerate() {
                list.list.CopyTextureRegion(
                    &sub(&self.dest, i),
                    0,
                    0,
                    0,
                    &rows(&blank, *foot),
                    None,
                );
            }
        }
        list.keep(&blank);
    }
}

#[test]
#[ignore = "requires local D3D12 adapter and numeric copy shapes from the driving capture"]
fn measured_packed_texture_copies() {
    let fixture = std::env::var_os("VICTORY_TEST_PACKED_TEXTURE_SHAPES").unwrap();
    let rows = std::fs::read_to_string(fixture).unwrap();
    let host = host().expect("a D3D12 hardware adapter");
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter1, IDXGIFactory4,
    };
    let adapter = unsafe {
        CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))
            .unwrap()
            .EnumAdapterByLuid::<IDXGIAdapter1>(host.device.GetAdapterLuid())
            .unwrap()
            .GetDesc1()
            .unwrap()
    };
    println!(
        "timestamp device: {}",
        String::from_utf16_lossy(&adapter.Description).trim_end_matches('\0')
    );
    let list = host.new_list().unwrap();
    list.close();
    list.reset();
    let mut pairs = Vec::new();
    let mut keys = HashMap::new();
    let mut order = Vec::new();
    for row in rows.lines() {
        let shape = row
            .split_whitespace()
            .map(|s| s.parse::<u32>().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(shape.len(), 9);
        let id = *keys.entry((shape[0], shape[1])).or_insert_with(|| {
            let index = pairs.len();
            pairs.push(Pair::new(host, &list, &shape));
            index
        });
        order.push(id);
    }
    assert!(!order.is_empty());
    list.close();
    host.execute_sync_internal(&list);
    let mut heap = None;
    unsafe {
        host.device
            .CreateQueryHeap(
                &D3D12_QUERY_HEAP_DESC {
                    Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                    Count: 2,
                    NodeMask: 0,
                },
                &mut heap,
            )
            .unwrap();
    }
    let heap: ID3D12QueryHeap = heap.unwrap();
    let (ticks, p) = host.shared_buffer(16).unwrap();
    let hz = unsafe { host.queue().GetTimestampFrequency().unwrap() } as f64;
    let mut timings = [Vec::new(), Vec::new()];
    for pair in 0..19 {
        for k in 0..2 {
            let arm = (pair + k) % 2;
            if pair == 0 {
                list.reset();
                for x in &pairs {
                    x.clear_destination(host, &list);
                }
                list.close();
                host.execute_sync_internal(&list);
            }
            list.reset();
            unsafe {
                list.list.EndQuery(&heap, D3D12_QUERY_TYPE_TIMESTAMP, 0);
            }
            for &i in &order {
                let x = &pairs[i];
                if arm == 1 {
                    record_direct_alias(&list, &x.source, &x.dest);
                } else {
                    record_through(&list, &x.through, &x.source, &x.dest);
                }
            }
            unsafe {
                list.list.EndQuery(&heap, D3D12_QUERY_TYPE_TIMESTAMP, 1);
                list.list
                    .ResolveQueryData(&heap, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &ticks, 0);
            }
            list.close();
            host.execute_sync_internal(&list);
            let elapsed = unsafe { p.cast::<u64>().add(1).read() - p.cast::<u64>().read() };
            assert_ne!(elapsed, 0);
            if pair >= 3 {
                timings[arm].push(1e3 * elapsed as f64 / hz);
            }
            if pair == 0 {
                for x in &pairs {
                    x.verify(host, &list);
                }
            }
        }
    }
    println!(
        "{} captured copies with {} distinct pairs; checked both readbacks, all active bytes",
        order.len(),
        pairs.len()
    );
    for (name, data) in ["buffer route", "direct route"]
        .into_iter()
        .zip(&mut timings)
    {
        println!("{name} GPU ms in sample order: {data:.4?}");
        data.sort_by(f64::total_cmp);
        println!(
            "{name}: GPU median {:.4} ms, min {:.4}, max {:.4}, {} measurements",
            (data[7] + data[8]) / 2.,
            data[0],
            data[15],
            data.len()
        );
    }
}
