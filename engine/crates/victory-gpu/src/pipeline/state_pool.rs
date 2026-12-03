//! Immutable graphics state shared by pipelines with different shaders.
//! The binary key is the complete, existing pipeline-book representation.
use super::GraphicsState;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Deref;
use std::sync::{Arc, Mutex, OnceLock};

const LIMIT: usize = 8 << 20;
const MAX_STATES: usize = 2048;

pub(crate) struct Shared {
    state: Box<GraphicsState>,
    description: Box<str>,
}

// The only pointer fields are the input semantics. Admission verifies that
// each points into its corresponding owned CString. Both stay immutable.
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

pub(crate) enum Recipe {
    Owned(Box<GraphicsState>),
    Shared(Arc<Shared>),
}

impl Deref for Recipe {
    type Target = GraphicsState;
    fn deref(&self) -> &Self::Target {
        match self {
            Self::Owned(g) => g,
            Self::Shared(g) => &g.state,
        }
    }
}

impl Recipe {
    pub(super) fn update_key(&self, hash: &mut blake3::Hasher) {
        match self {
            Self::Owned(g) => hash.update(g.describe().as_bytes()),
            Self::Shared(g) => hash.update(g.description.as_bytes()),
        };
    }
}

#[derive(Default)]
struct Pool {
    entries: HashMap<Box<[u8]>, Arc<Shared>>,
    charged: usize,
    hits: u64,
    refused: u64,
    reported: u64,
}

fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| crate::switch::on("VICTORY_V2_GRAPHICS_STATES"))
}

fn pool() -> &'static Mutex<Pool> {
    static POOL: OnceLock<Mutex<Pool>> = OnceLock::new();
    POOL.get_or_init(Mutex::default)
}

fn encodable(g: &GraphicsState) -> bool {
    // The book encodes counts and semantic lengths in one byte. Limit this
    // cache to normal D3D12 input layouts; unusual inputs stay owned.
    g.inputs.len() == g.names.len()
        && g.inputs.len() <= 32
        && g.inputs.iter().zip(&g.names).all(|(input, name)| {
            input.SemanticName.0 == name.as_ptr().cast() && name.as_bytes().len() <= 255
        })
}

impl Pool {
    fn intern(&mut self, key: &[u8], state: Box<GraphicsState>) -> Recipe {
        if let Some(found) = self.entries.get(key) {
            self.hits += 1;
            return Recipe::Shared(found.clone());
        }
        if self.entries.len() == MAX_STATES || self.charged >= LIMIT {
            self.refused += 1;
            return Recipe::Owned(state);
        }
        let description = state.describe().into_boxed_str();
        let bytes = key.len()
            + description.len()
            + size_of::<GraphicsState>()
            + state.names.capacity() * size_of::<std::ffi::CString>()
            + state.inputs.capacity()
                * size_of::<windows::Win32::Graphics::Direct3D12::D3D12_INPUT_ELEMENT_DESC>()
            + state
                .names
                .iter()
                .map(|s| s.as_bytes_with_nul().len())
                .sum::<usize>()
            + 128; // Arc, boxed key, hash-table entry and allocation overhead.
        if bytes > LIMIT - self.charged {
            self.refused += 1;
            return Recipe::Owned(state);
        }
        self.charged += bytes;
        let shared = Arc::new(Shared { state, description });
        self.entries.insert(key.into(), shared.clone());
        Recipe::Shared(shared)
    }
}

pub(super) fn prepare(state: Box<GraphicsState>) -> Recipe {
    if !enabled() || !encodable(&state) {
        return Recipe::Owned(state);
    }
    thread_local! { static KEY: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) }; }
    KEY.with_borrow_mut(|key| {
        key.clear();
        state.put(key);
        pool()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .intern(key, state)
    })
}

pub(crate) fn report() {
    if !enabled() {
        return;
    }
    let mut p = pool().lock().unwrap_or_else(|e| e.into_inner());
    let activity = p.hits + p.entries.len() as u64 + p.refused;
    if activity != p.reported {
        p.reported = activity;
        tracing::info!(target: "victory_v3", hits=p.hits, states=p.entries.len(), charged=p.charged,
            refused=p.refused, "V2 immutable graphics state (session total)");
    }
}

#[cfg(test)]
#[path = "state_pool_tests.rs"]
mod tests;
