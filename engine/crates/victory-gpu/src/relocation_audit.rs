//! One recording-time event per program and outcome. No command is issued by the audit.
use std::fmt::Arguments;
use std::sync::{OnceLock, atomic::{AtomicU64, Ordering}};

use super::GUEST_HASH;

// A second complete container in this title's shader book has the same entry-point name.
const ALTERNATE_HASH: [u8; 32] = [
    0x22,0x33,0x80,0x86,0xea,0x4c,0x53,0x64,0xe4,0x1c,0xca,0x9c,0xbf,0x49,0xee,0xcc,
    0x14,0xd3,0x80,0xaa,0x37,0x3a,0xaf,0x68,0xd3,0x6a,0x5a,0xfd,0xe0,0x20,0xca,0xcf,
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Program { Optimized, Alternate }

#[derive(Clone, Copy, Debug)]
pub(crate) enum Event {
    ShaderSeen, DirectRequested, IndirectRequested, BindFailed, PipelineUnavailable,
    PolicyOmission, WrongPipelineKind, AlternateUsesStock, ThreadCount, GroupCount,
    ClassifierDisabled, RootBindings, MissingGuestTable, GuestViewKind, GuestRange,
    GuestAlias, NoHostHeap, HostSlotBounds, MissingHeldResource, UnprovenBacking,
    HostAlias, NoIndirectSignature, NoKernel, NoScratch, ClassifierRecorded,
}

pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = crate::switch::on("VICTORY_V2_RELOCATION_AUDIT");
        if on { tracing::info!(target:"victory_v3", "V2 relocation audit enabled"); }
        on
    })
}

fn identity(hash: &[u8; 32]) -> Option<Program> {
    match *hash {
        GUEST_HASH => Some(Program::Optimized),
        ALTERNATE_HASH => Some(Program::Alternate),
        _ => None,
    }
}

pub(crate) fn seen(stage: &str, hash: &[u8; 32]) -> Option<Program> {
    if stage != "compute" || !enabled() { return None; }
    let program = identity(hash)?;
    program.note(Event::ShaderSeen, format_args!("container available to pipeline creation"));
    Some(program)
}

fn first(seen: &AtomicU64, event: Event) -> bool {
    let bit = 1u64 << event as u32;
    seen.load(Ordering::Relaxed) & bit == 0 && seen.fetch_or(bit, Ordering::Relaxed) & bit == 0
}

impl Program {
    pub(crate) fn note(self, event: Event, detail: Arguments<'_>) {
        static OPTIMIZED: AtomicU64 = AtomicU64::new(0);
        static ALTERNATE: AtomicU64 = AtomicU64::new(0);
        let mask = match self { Self::Optimized => &OPTIMIZED, Self::Alternate => &ALTERNATE };
        if first(mask, event) {
            tracing::info!(target:"victory_v3", program=?self, reason=?event, %detail, "V2 relocation audit");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_complete_known_identity_and_reports_each_outcome_once() {
        assert_eq!(identity(&GUEST_HASH),Some(Program::Optimized));
        assert_eq!(identity(&ALTERNATE_HASH),Some(Program::Alternate));
        let mut near = GUEST_HASH;
        near[31] ^= 1;
        assert_eq!(identity(&near),None);
        let mask = AtomicU64::new(0);
        assert!(first(&mask, Event::BindFailed));
        assert!(!first(&mask, Event::BindFailed));
        assert!(first(&mask, Event::ClassifierRecorded));
        assert!(!first(&mask, Event::ClassifierRecorded));
    }
}
