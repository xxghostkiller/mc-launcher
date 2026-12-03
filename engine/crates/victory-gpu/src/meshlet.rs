//! A single verified wave64 program that needs both halves of its ballot on a wave32 host.
//! Leave every other shader, including intentional BVH omissions, on Render3's path.
use std::sync::{Mutex, OnceLock};
use victory_meshlet_wave32::{self as donor, emit as folded};
use victory_shader::{HwStage, RootType, ShaderError, emit::{self, HostShader, UserData}};

const HEADER: [u8; 16] = [0xb8,0x5d,0x78,0xdd,0x26,0xe6,0x96,0x3e,0x95,0xfa,0x09,0xcd,0xf5,0x59,0x6d,0xb6];
const HASH: [u8; 32] = [0x6b,0x82,0xbc,0x7d,0x22,0x01,0x6c,0xb5,0xd2,0xce,0x3f,0xdc,0xd6,0x3e,0xa5,0xf0,0x86,0x1c,0x63,0xe7,0xc5,0x98,0xe7,0x86,0x24,0x97,0x32,0x3e,0xc4,0x80,0xd6,0xa1];

// Compile-time checks on the shared descriptor and root register conventions.
const _: () = {
    assert!(emit::USER_DATA_SPACE == folded::USER_DATA_SPACE && emit::ROOT_CBV_SPACE == folded::ROOT_CBV_SPACE);
    assert!(emit::SLOT_STRIDES == folded::SLOT_STRIDES && emit::SLOT_STRIDES_COUNT == folded::SLOT_STRIDES_COUNT);
    assert!(emit::VIEW_STRIDE_BITS == folded::VIEW_STRIDE_BITS && emit::VIEW_INTEGER == folded::VIEW_INTEGER && emit::VIEW_SIGNED == folded::VIEW_SIGNED);
};

fn selected(input: &[u8]) -> bool {
    input.get(4..20) == Some(HEADER.as_slice()) && blake3::hash(input).as_bytes() == &HASH
}

pub fn translate_if_selected(bytes: &[u8]) -> Option<Result<HostShader, ShaderError>> {
    lookup(bytes).map(|result| result.map(|(shader, _hit)| shader))
}

pub(super) fn lookup(bytes: &[u8]) -> Option<Result<(HostShader, bool), ShaderError>> {
    // Most programs only pay for the container digest comparison.
    if !selected(bytes) { return None; }
    let [wave, limit, raw, rdna] = emit::host_settings();
    static ON: OnceLock<bool> = OnceLock::new();
    if wave != 32 || !*ON.get_or_init(|| std::env::var_os("VICTORY_V4_MESHLET_FOLD").is_none_or(|v| v != "0")) {
        return None;
    }
    // This is a separate compiler instance. Serialize its host-setting updates and cache the
    // single immutable source only while the adapter settings match.
    static CACHE: Mutex<Option<([u32; 4], HostShader)>> = Mutex::new(None);
    let key = [wave, limit, raw, rdna];
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((old, shader)) = &*cache && *old == key { return Some(Ok((shader.clone(), true))); }
    folded::set_host_max_wave(wave);
    folded::set_view_heap_limit(limit);
    folded::set_raw_views(raw);
    folded::set_host_rdna(rdna != 0);
    Some(translate(bytes).map(|shader| {
        *cache = Some((key, shader.clone()));
        tracing::info!(hash = "6b82bc7d22016cb5", guest_threads = 1024, host_threads = 512, "compiled exact wave32 meshlet collector");
        (shader, false)
    }))
}

fn translate(bytes: &[u8]) -> Result<HostShader, ShaderError> {
    let h = folded::exact_meshlet_fold(bytes).map_err(|e| {
        tracing::warn!(error = %e, "exact meshlet wave32 translation failed");
        ShaderError::Unsupported { offset: 0, what: "exact meshlet wave32 fold" }
    })?;
    let table = donor::RootType::Table;
    let constants = donor::RootType::Constants;
    let layout = [(4, 0, table, 0), (5, 1, table, 0), (6, 2, constants, 0)];
    if h.stage != donor::HwStage::Cs || !h.samplers.is_empty() || !h.static_samplers.is_empty()
        || !h.root_cbvs.is_empty() || h.root_srvs != [folded::SLOT_STRIDES] || !h.root_uavs.is_empty()
        || !h.root_indexed_views.is_empty() || h.ray_queries.found() != 0
        || !h.user_data.iter().map(|u| (u.index,u.slot,u.root,u.dword)).eq(layout)
    {
        return Err(ShaderError::Malformed("folded meshlet shader has incompatible root bindings"));
    }
    let user_data = h.user_data.iter().map(|u| UserData {
        index: u.index, slot: u.slot, root: if u.root == table { RootType::Table } else { RootType::Constants }, dword: u.dword,
    }).collect();
    Ok(HostShader { stage: HwStage::Cs, dxil: h.dxil, user_data, samplers: vec![],
        static_samplers: vec![], root_cbvs: vec![], root_srvs: h.root_srvs, root_uavs: vec![], root_indexed_views: vec![] })
}

#[cfg(test)]
mod tests {
    #[test]
    fn meshlet_header_alone_cannot_replace_a_shader() {
        let mut mock = [0; 64];
        mock[4..20].copy_from_slice(&super::HEADER);
        assert!(!super::selected(&mock));
        assert!(!super::selected(&[]));
    }
}

/// Optional bounded producer/consumer attribution. Record guest buffer ranges only in memory.
/// A subsequent indexed draw may read a suballocation inside the same UAV. The overlap does
/// not establish which writer produced every byte. Recording order can differ from GPU order.
pub(super) mod provenance {
    use std::sync::{Mutex, OnceLock};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::collections::VecDeque;

    static RANGES: Mutex<VecDeque<(u64,u64,u64)>> = Mutex::new(VecDeque::new());
    static MATCHES: Mutex<Vec<String>> = Mutex::new(Vec::new());
    static WRITES: AtomicU64 = AtomicU64::new(0);
    pub(crate) fn on() -> bool {
        static ON: OnceLock<bool> = OnceLock::new();
        *ON.get_or_init(|| std::env::var_os("VICTORY_V4_MESHLET_TRACE").is_some_and(|v| v == "1"))
    }
    pub(crate) fn dispatch(range: Option<(u64,u64)>, groups: [u32;3]) {
        let n=WRITES.fetch_add(1,Ordering::Relaxed)+1;
        if n == 1 || n.is_multiple_of(128) {
            tracing::info!(target: "victory_v4", count=n, ?groups, u14_resolved=range.is_some(), "meshlet collector recorded");
        }
        let Some((base,len))=range else {return};
        let Some(end)=base.checked_add(len) else {return};
        let frame=crate::frame::current();
        let mut ranges=RANGES.lock().unwrap_or_else(|e|e.into_inner());
        ranges.retain(|&(a,b,f)| f.saturating_add(2)>=frame && (base,end)!=(a,b));
        if ranges.len()==16 { ranges.pop_front(); }
        ranges.push_back((base,end,frame));
    }
    pub(crate) fn indexed(address:u64, stride:u32, max:u32, pipeline:&str) {
        if WRITES.load(Ordering::Relaxed)==0 || max==0 || stride<20 {return;}
        let Some(end)=address.checked_add(20) else {return};
        let frame=crate::frame::current();
        let matched=RANGES.lock().unwrap_or_else(|e|e.into_inner()).iter().any(|&(a,b,f)| {
            f<=frame && frame-f<=2 && a<=address && end<=b && (address-a).is_multiple_of(20)
        });
        if !matched {return;}
        let mut seen=MATCHES.lock().unwrap_or_else(|e|e.into_inner());
        if seen.len()<16 && !seen.iter().any(|p|p==pipeline) {
            seen.push(pipeline.to_owned());
            tracing::info!(target:"victory_v4",pipeline,stride,max,"indexed indirect arguments overlap meshlet u14 view");
        }
    }
}
