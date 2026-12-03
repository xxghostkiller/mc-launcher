//! An immutable submission-local payload for existing changed-word dispatches.
//! Each record carries one offset and four, two or one consecutive words.
//! DirtyUpload intervals are joined and disjoint. The three streams can thus
//! be consumed in any order without writing across an unchanged byte.
use super::short;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Counts {
    pub quads: usize,
    pub doubles: usize,
    pub singles: usize,
}

impl Counts {
    pub fn note(&mut self, words: usize) {
        self.quads += words / 4;
        self.doubles += (words % 4) / 2;
        self.singles += words % 2;
    }

    pub fn add(&mut self, other: Self) {
        self.quads += other.quads;
        self.doubles += other.doubles;
        self.singles += other.singles;
    }

    pub fn words(self) -> usize {
        self.quads * 4 + self.doubles * 2 + self.singles
    }

    pub fn records(self) -> usize {
        self.quads + self.doubles + self.singles
    }

    pub fn bytes(self) -> usize {
        (self.records() + self.words()) * 4
    }

    pub fn worthwhile(self, payload_start: u64) -> bool {
        self.words() >= 1024
            && self.records() * 5 <= self.words() * 4
            && payload_start.saturating_add(self.bytes() as u64) <= u32::MAX as u64
    }

    pub fn streams(self, base: usize) -> [usize; 3] {
        let doubles = base + self.quads * 20;
        [base, doubles, doubles + self.doubles * 12]
    }

    pub fn advance(self, write: &mut [usize; 3]) {
        write[0] += self.quads * 20;
        write[1] += self.doubles * 12;
        write[2] += self.singles * 8;
    }
}

unsafe fn put<const WORDS: usize>(from: *const u8, offset: usize, write: &mut *mut u32) {
    // SAFETY: caller provides a DWORD-aligned private output for this record
    // and at least WORDS * 4 readable bytes. Access source bytes without
    // assuming any stronger alignment than the original scalar word reads.
    unsafe {
        (*write).write(offset as u32);
        std::ptr::copy_nonoverlapping(from.add(offset), write.add(1).cast::<u8>(), WORDS * 4);
        *write = write.add(WORDS + 1);
    }
}

/// The three destinations belong exclusively to this worker and hold
/// exactly the record counts obtained from this same immutable range slice.
pub(super) unsafe fn pack(from: usize, ranges: &[(usize, usize)], streams: [usize; 3]) {
    let [mut q, mut d, mut s] = streams.map(|p| p as *mut u32);
    let from = from as *const u8;
    for &(mut a, b) in ranges.iter().filter(|&&(a, b)| short(a, b - a)) {
        unsafe {
            while b - a >= 16 {
                put::<4>(from, a, &mut q);
                a += 16;
            }
            if b - a >= 8 {
                put::<2>(from, a, &mut d);
                a += 8;
            }
            if a != b {
                put::<1>(from, a, &mut s);
            }
        }
    }
}
