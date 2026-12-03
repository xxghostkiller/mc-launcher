//! Non-GPU preconditions shared with the captured-dispatch verifier.
pub(crate) fn table_slot(byte_offset: u32, heap_slots: u32, view_clamp: u32) -> Option<u32> {
    let slot = byte_offset / 32;
    let cbv = slot.checked_add(3)?;
    (byte_offset % 32 == 0 && cbv < heap_slots && cbv < view_clamp).then_some(slot)
}

pub(crate) fn raw(pc_format: u32, words: &[u32]) -> bool {
    pc_format == 39 && words.get(1) == Some(&1) && words.get(5) == Some(&0) && words.get(8) == Some(&1)
}

pub(crate) fn fits(slot: usize, bytes: u64) -> bool {
    [48,12,1024,36].get(slot).is_some_and(|&min| bytes >= min)
}

pub(crate) fn distinct<T: Eq>(ids: &[T; 4]) -> bool {
    ids.iter().enumerate().all(|(i,id)| !ids[..i].contains(id))
}
