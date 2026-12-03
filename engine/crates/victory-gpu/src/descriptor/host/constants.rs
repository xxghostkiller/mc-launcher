//! Publish private submission CBVs and their raw twins into dynamic slots.
//! The bounded CPU descriptor heap is reused by a worker. Its descriptors
//! are indexed only while copying a single batch of one live source buffer.
use super::*;
use std::collections::{HashMap, HashSet};

const SLOTS: usize = 128;

#[cfg(test)]
mod tests;

pub(super) fn raw_desc(offset: u64, bytes: u32) -> D3D12_SHADER_RESOURCE_VIEW_DESC {
    D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: DXGI_FORMAT_R32_TYPELESS,
        ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Buffer: D3D12_BUFFER_SRV {
                FirstElement: offset / 4,
                NumElements: bytes / 4,
                StructureByteStride: 0,
                Flags: D3D12_BUFFER_SRV_FLAG_RAW,
            },
        },
    }
}

struct Templates {
    _heap: ID3D12DescriptorHeap,
    start: usize,
    step: usize,
    sources: HashMap<(u64, u32, bool), D3D12_CPU_DESCRIPTOR_HANDLE>,
    destinations: HashSet<u32>,
    copies: TableBatch,
}

impl Templates {
    fn new(host: &crate::host::Host) -> Option<Self> {
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        // SAFETY: CPU-only descriptors used by one thread, one device.
        unsafe {
            let heap: ID3D12DescriptorHeap = host
                .device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: 2 * SLOTS as u32,
                    ..Default::default()
                })
                .ok()?;
            Some(Self {
                start: heap.GetCPUDescriptorHandleForHeapStart().ptr,
                step: host.device.GetDescriptorHandleIncrementSize(kind) as usize,
                _heap: heap,
                sources: HashMap::with_capacity(SLOTS),
                destinations: HashSet::with_capacity(SLOTS),
                copies: TableBatch::default(),
            })
        }
    }
}

thread_local! {
    static TEMPLATES: std::cell::OnceCell<Option<std::cell::RefCell<Templates>>> = const { std::cell::OnceCell::new() };
}

pub(super) fn publish(
    target: &HostHeap,
    host: &crate::host::Host,
    buffer: &ID3D12Resource,
    buffer_gpu: u64,
    keep: Option<&ID3D12Resource>,
    slots: &[(u32, u64, u32)],
) -> bool {
    if slots.len() < 16 || target.sampler {
        return false;
    }
    TEMPLATES
        .try_with(|cell| {
            let Some(cell) = cell.get_or_init(|| Templates::new(host).map(std::cell::RefCell::new))
            else {
                return false;
            };
            let mut stage = cell.borrow_mut();
            let stage = &mut *stage;
            let mut published = 0;
            for chunk in slots.chunks(SLOTS) {
                stage.sources.clear();
                stage.destinations.clear();
                // CopyDescriptors requires nonoverlapping destinations. A repeated
                // slot or a null-length CBV takes the ordered scalar path.
                if chunk
                    .iter()
                    .any(|&(i, _, n)| n == 0 || !stage.destinations.insert(i))
                {
                    for &slot in chunk {
                        if let Some(old) =
                            target.write_constant_slot(host, buffer, buffer_gpu, keep, slot)
                        {
                            stage.copies.retired.push(old);
                        }
                    }
                    target.flush_table_batch(&mut stage.copies);
                    continue;
                }
                for &(index, gpu, size) in chunk {
                    let bytes = constant_bytes(size);
                    let twin = (index as usize) < target.twins.len();
                    let at = stage.start + 2 * stage.sources.len() * stage.step;
                    let source = *stage.sources.entry((gpu, bytes, twin)).or_insert_with(|| {
                        let cbv = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: at };
                        let desc = D3D12_CONSTANT_BUFFER_VIEW_DESC {
                            BufferLocation: gpu,
                            SizeInBytes: bytes,
                        };
                        // SAFETY: two adjacent CPU-private slots and the same
                        // validated GPU range as the ordinary write_constant_slot.
                        unsafe {
                            host.device.CreateConstantBufferView(Some(&desc), cbv);
                            if twin {
                                let raw = raw_desc(gpu - buffer_gpu, bytes);
                                host.device.CreateShaderResourceView(
                                    buffer,
                                    Some(&raw),
                                    D3D12_CPU_DESCRIPTOR_HANDLE {
                                        ptr: at + stage.step,
                                    },
                                );
                            }
                        }
                        cbv
                    });
                    stage.copies.srcs.push(source);
                    stage.copies.dsts.push(target.cpu(index));
                    if twin {
                        stage.copies.srcs.push(D3D12_CPU_DESCRIPTOR_HANDLE {
                            ptr: source.ptr + stage.step,
                        });
                        stage.copies.dsts.push(target.cpu(target.raw + index));
                    }
                }
                target.flush_table_batch(&mut stage.copies);
                published += chunk.len() as u64;
                for &(index, _, _) in chunk {
                    if let Some(mark) = target.twins.get(index as usize) {
                        mark.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    #[cfg(feature = "diagnostics")]
                    for i in std::iter::once(index).chain(((index as usize) < target.twins.len()).then_some(target.raw + index)) {
                        if let Some(stamp) = target.written.get(i as usize) {
                            stamp.store(
                                crate::host::coarse_ms() as u32,
                                std::sync::atomic::Ordering::Relaxed,
                            );
                        }
                    }
                    target.write_stride(index, 0);
                    if let Some(old) = target.replace_kept_ref(index, keep) {
                        stage.copies.retired.push(old);
                    }
                }
            }
            target.flush_table_batch(&mut stage.copies);
            if published != 0 {
                static SLOTS_PUBLISHED: AtomicU64 = AtomicU64::new(0);
                let old = SLOTS_PUBLISHED.fetch_add(published, Ordering::Relaxed);
                let slots = old + published;
                if old == 0 || old >> 20 != slots >> 20 {
                    tracing::info!(target: "victory_v3", slots, "Maximum V2 constant slots batch published");
                }
            }
            true
        })
        .unwrap_or(false)
}
