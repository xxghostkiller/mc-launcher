//! Sample the device's own adapter from the existing native-frame meter.
//! The allocator can apply a user cap to its budget. These fields carry
//! the OS values for this process, with each segment queried independently.
use super::*;

#[derive(Default)]
pub(super) struct Sample {
    pub local_budget: Option<u64>,
    pub local_usage: Option<u64>,
    pub nonlocal_budget: Option<u64>,
    pub nonlocal_usage: Option<u64>,
}

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_MAX_V4_MEMORY_TELEMETRY"))
}

fn query(
    adapter: &IDXGIAdapter3,
    group: DXGI_MEMORY_SEGMENT_GROUP,
) -> Option<DXGI_QUERY_VIDEO_MEMORY_INFO> {
    let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
    // SAFETY: the rendering device uses node 0. DXGI fills this output.
    unsafe { adapter.QueryVideoMemoryInfo(0, group, &mut info) }.ok()?;
    Some(info)
}

fn values(
    local: Option<DXGI_QUERY_VIDEO_MEMORY_INFO>,
    shared: Option<DXGI_QUERY_VIDEO_MEMORY_INFO>,
) -> Sample {
    Sample {
        local_budget: local.map(|v| v.Budget >> 20),
        local_usage: local.map(|v| v.CurrentUsage >> 20),
        nonlocal_budget: shared.map(|v| v.Budget >> 20),
        nonlocal_usage: shared.map(|v| v.CurrentUsage >> 20),
    }
}

pub(super) fn sample() -> Sample {
    if !enabled() {
        return Sample::default();
    }
    let adapter = host().and_then(|h| h.adapter.as_ref());
    let local = adapter.and_then(|a| query(a, DXGI_MEMORY_SEGMENT_GROUP_LOCAL));
    let shared = adapter.and_then(|a| query(a, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL));
    let resident_calls = RESIDENT[0].load(Ordering::Relaxed);
    let [
        upload_requests,
        upload_bytes,
        shared_requests,
        shared_bytes,
        card_requests,
        card_bytes,
    ] = MADE.each_ref().map(|n| n.load(Ordering::Relaxed));
    let [
        texture_released,
        texture_released_bytes,
        texture_recreated,
        texture_recreated_bytes,
    ] = [2, 3, 4, 5].map(|i| crate::resource::KINDS[i].load(Ordering::Relaxed));
    let [
        vector_resources,
        vector_words,
        vector_records,
        vector_bytes_saved,
    ] = send::vector_stats();
    tracing::info!(target:"victory_v3", local_query=local.is_some(), nonlocal_query=shared.is_some(),
        resident_calls, resident_failures=RESIDENT_FAILURES.load(Ordering::Relaxed),
        resident_us=RESIDENT[1].load(Ordering::Relaxed), resident_peak_us=RESIDENT[2].load(Ordering::Relaxed),
        upload_requests, upload_bytes, shared_requests, shared_bytes, card_requests, card_bytes,
        texture_released, texture_released_bytes, texture_recreated, texture_recreated_bytes,
        vector_resources, vector_words, vector_records, vector_bytes_saved,
        "Maximum V4 memory allocation and residency (session totals)");
    values(local, shared)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_report_missing_segment_and_uncapped_budget() {
        let raw = DXGI_QUERY_VIDEO_MEMORY_INFO {
            Budget: 7235 << 20,
            CurrentUsage: (7431 << 20) + 12345,
            ..Default::default()
        };
        let read = values(Some(raw), None);
        assert_eq!(
            (read.local_budget, read.local_usage),
            (Some(7235), Some(7431))
        );
        assert_eq!((read.nonlocal_budget, read.nonlocal_usage), (None, None));
    }

    #[test]
    fn memory_report_rtx_adapter() {
        let host = host().expect("D3D12 host");
        let adapter = host.adapter.as_ref().expect("rendering adapter");
        let local = query(adapter, DXGI_MEMORY_SEGMENT_GROUP_LOCAL).expect("local memory segment");
        let shared =
            query(adapter, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL).expect("nonlocal memory segment");
        assert!(local.Budget > 0 && shared.Budget > 0);
        eprintln!(
            "unmodified driver budgets and process usage in MiB: local {}/{} nonlocal {}/{}",
            local.CurrentUsage >> 20,
            local.Budget >> 20,
            shared.CurrentUsage >> 20,
            shared.Budget >> 20
        );
        let sample = sample();
        if enabled() {
            assert!(sample.local_budget.is_some() && sample.nonlocal_budget.is_some());
        }
    }
}
