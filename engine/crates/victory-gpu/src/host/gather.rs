//! Gather many small slices of the same device buffer into disjoint offsets
//! of a submission's private staging buffer. No write history or page digest
//! is consulted: the source is read on the queue at the original copy level.

use super::*;

pub(super) type Region<'a> = (&'a ID3D12Resource, u64, u64, u64);
const MIN_COPIES: usize = 32;
const MAX_BYTES_PER_COPY: u64 = 64 << 10;

const SOURCE: &str = r#"
ByteAddressBuffer source : register(t0);
ByteAddressBuffer jobs : register(t1);
RWByteAddressBuffer target : register(u0);
[RootSignature("SRV(t0), SRV(t1), UAV(u0)")]
[numthreads(32, 1, 1)]
void main(uint group : SV_GroupID, uint lane : SV_GroupIndex) {
    uint3 job = jobs.Load3(group * 16);
    for (uint i = lane * 4; i < job.z; i += 32 * 4)
        target.Store(job.y + i, source.Load(job.x + i));
}
"#;

pub(super) struct Kernel {
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
}

impl Kernel {
    fn new(host: &Host) -> windows::core::Result<Self> {
        let code = compile(
            SOURCE,
            windows::core::s!("main"),
            windows::core::s!("cs_5_1"),
        )?;
        // SAFETY: the compiled blob contains the root signature. Both objects
        // belong to this device and remain alive in Host through completion.
        unsafe {
            let root: ID3D12RootSignature = host.device.CreateRootSignature(0, &code)?;
            let pso =
                host.device
                    .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                        pRootSignature: std::mem::transmute_copy(&root),
                        CS: D3D12_SHADER_BYTECODE {
                            pShaderBytecode: code.as_ptr().cast(),
                            BytecodeLength: code.len(),
                        },
                        ..Default::default()
                    })?;
            Ok(Self { root, pso })
        }
    }

    /// Caller holds the destination UAV and the list through queue completion.
    pub(super) unsafe fn bind(&self, list: &ID3D12GraphicsCommandList, target: u64) {
        unsafe {
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(&self.pso);
            list.SetComputeRootUnorderedAccessView(2, target);
        }
    }

    /// One 16-byte [source offset, target offset, byte count, reserved] record
    /// per group; the caller validates alignment, bounds and disjoint writes.
    pub(super) unsafe fn dispatch(
        &self,
        list: &ID3D12GraphicsCommandList,
        src: u64,
        table: u64,
        count: u32,
    ) {
        unsafe {
            list.SetComputeRootShaderResourceView(0, src);
            list.SetComputeRootShaderResourceView(1, table);
            list.Dispatch(count, 1, 1);
        }
    }
}

pub(super) fn kernel(host: &Host) -> Option<&Kernel> {
    host.gather
        .get_or_init(|| {
            Kernel::new(host)
                .map_err(|e| {
                    tracing::warn!(error=%e, "GPU staging kernel unavailable; using buffer copies");
                })
                .ok()
        })
        .as_ref()
}

pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_MAX_GPU_GATHER"))
}

pub(super) struct Plan<'a> {
    kernel: &'a Kernel,
    table: u64,
}

fn valid_slice(
    src: u64,
    dst: u64,
    bytes: u64,
    previous_end: u64,
    src_size: u64,
    dst_size: u64,
) -> bool {
    bytes > 0
        && bytes <= MAX_BYTES_PER_COPY
        && (src | dst | bytes).is_multiple_of(4)
        && dst >= previous_end
        && src
            .checked_add(bytes)
            .is_some_and(|end| end <= src_size && end <= 1u64 << 32)
        && dst
            .checked_add(bytes)
            .is_some_and(|end| end <= dst_size && end <= 1u64 << 32)
}

pub(super) fn prepare<'a>(
    host: &'a Host,
    list: &HostList,
    target: &ID3D12Resource,
    reads: &[Region<'_>],
) -> Option<Plan<'a>> {
    if reads.len() < MIN_COPIES || reads.len() > 65_535 {
        return None;
    }
    // SAFETY: live resources borrowed for the duration of recording.
    let dst_size = unsafe { target.GetDesc() }.Width;
    let mut previous_end = 0;
    let mut runs = 0;
    for group in reads.chunk_by(|a, b| a.0.as_raw() == b.0.as_raw()) {
        runs += 1;
        let src = group[0].0;
        let desc = unsafe { src.GetDesc() };
        if src.as_raw() == target.as_raw()
            || desc.Dimension != D3D12_RESOURCE_DIMENSION_BUFFER
            || desc
                .Flags
                .contains(D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE)
        {
            return None;
        }
        for &(_, src, dst, len) in group {
            if !valid_slice(src, dst, len, previous_end, desc.Width, dst_size) {
                return None;
            }
            previous_end = dst + len;
        }
    }
    if runs * 8 > reads.len() {
        return None;
    }
    let kernel = kernel(host)?;
    // Submissions with only a few hundred records need a small upload, not a
    // new 4 MiB scratch arena. This table is never a GPU write destination.
    let upload = take_list_upload(host, (reads.len() * 16) as u64, false)?;
    // SAFETY: the upload owns a mapped, suitably aligned allocation of this
    // size. Ownership passes to the list before the GPU address is published.
    let table = unsafe { upload.buffer.GetGPUVirtualAddress() };
    let entries =
        unsafe { std::slice::from_raw_parts_mut(upload.data as *mut [u32; 4], reads.len()) };
    for (entry, &(_, src, dst, len)) in entries.iter_mut().zip(reads) {
        *entry = [src as u32, dst as u32, len as u32, 0];
    }
    list.deferred().hold_pooled_upload(upload);
    Some(Plan { kernel, table })
}

impl Plan<'_> {
    pub(super) fn emit(
        &self,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        reads: &[Region<'_>],
    ) {
        // SAFETY: prepare checked all offsets. The caller transitions the private
        // destination to UAV and the sources to shader-readable state. Disjoint
        // destinations need no barrier between these dispatches.
        unsafe {
            self.kernel.bind(list, target.GetGPUVirtualAddress());
            let mut table = self.table;
            for group in reads.chunk_by(|a, b| a.0.as_raw() == b.0.as_raw()) {
                self.kernel.dispatch(
                    list,
                    group[0].0.GetGPUVirtualAddress(),
                    table,
                    group.len() as u32,
                );
                table += group.len() as u64 * 16;
                DISPATCHES.fetch_add(1, Ordering::Relaxed);
            }
        }
        COPIES.fetch_add(reads.len() as u64, Ordering::Relaxed);
    }
}

static COPIES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static DISPATCHES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(super) fn report() {
    let copies = COPIES.swap(0, Ordering::Relaxed);
    let dispatches = DISPATCHES.swap(0, Ordering::Relaxed);
    if copies != 0 || dispatches != 0 {
        tracing::info!(target:"victory_v3", copies, dispatches, "Maximum GPU staging gathers recorded");
    }
}
