//! PC FidelityFX backend adapted from the local NextGen V3 FidelityFX bridge (GPL-3.0-or-later).
//! The outer interposer owns context metadata and chooses the upscaler for each dispatch.
#![allow(non_snake_case)]
use std::ffi::c_void;
use std::sync::OnceLock;
use victory_gpu::external;
fn path() -> Option<std::path::PathBuf> {
    std::env::var_os("VICTORY_FSR_DLL")
        .filter(|p| !p.is_empty())
        .map(Into::into)
}
pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| path().is_some())
}
// ffxReturnCode_t
const OK: u32 = 0;
const ERROR: u32 = 1;
const ERROR_PARAMETER: u32 = 6;

// Description types (`ffx_api_types.h`, `ffx_api_dx12.h`, `ffx_upscale.h`).
const DESC_OVERRIDE_VERSION: u64 = 0x5;
const CREATE_BACKEND_DX12: u64 = 0x2;
const DISPATCH_UPSCALE: u64 = 0x1_0001;
const DISPATCH_GENERATE_REACTIVE_MASK: u64 = 0x1_0002;

type Create = unsafe extern "system" fn(*mut *mut c_void, *mut u8, *const c_void) -> u32;
type Destroy = unsafe extern "system" fn(*mut *mut c_void, *const c_void) -> u32;
type Header = unsafe extern "system" fn(*mut *mut c_void, *mut u8) -> u32;

struct Api {
    create: Create,
    destroy: Destroy,
    configure: Header,
    query: Header,
    dispatch: Header,
}

/// The PC DLL's functions, loaded on first use.
fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        let path = path()?;
        match load(&path) {
            Ok(api) => {
                println!(
                    "fidelityfx     {} (host, for the title's upscaler)",
                    path.display()
                );
                Some(api)
            }
            Err(error) => {
                tracing::error!(path = %path.display(), %error, "the PC FidelityFX DLL");
                None
            }
        }
    })
    .as_ref()
}

fn load(path: &std::path::Path) -> Result<Api, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW,
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: a NUL-terminated path. The DLL's own folder is searched for
    // what it needs.
    let module = unsafe {
        LoadLibraryExW(
            wide.as_ptr(),
            std::ptr::null_mut(),
            LOAD_WITH_ALTERED_SEARCH_PATH,
        )
    };
    if module.is_null() {
        return Err(format!(
            "LoadLibrary failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    let export = |name: &'static [u8]| {
        // SAFETY: a loaded module and a NUL-terminated name.
        unsafe { GetProcAddress(module, name.as_ptr()) }
            .map(|f| f as usize)
            .ok_or_else(|| {
                format!(
                    "no export {}",
                    String::from_utf8_lossy(&name[..name.len() - 1])
                )
            })
    };
    // SAFETY: the five exports have these signatures in every FidelityFX
    // API DLL (`ffx_api.h`).
    unsafe {
        Ok(Api {
            create: std::mem::transmute::<usize, Create>(export(b"ffxCreateContext\0")?),
            destroy: std::mem::transmute::<usize, Destroy>(export(b"ffxDestroyContext\0")?),
            configure: std::mem::transmute::<usize, Header>(export(b"ffxConfigure\0")?),
            query: std::mem::transmute::<usize, Header>(export(b"ffxQuery\0")?),
            dispatch: std::mem::transmute::<usize, Header>(export(b"ffxDispatch\0")?),
        })
    }
}

/// Words of title memory changed for one call, put back after it.
#[derive(Default)]
struct Patches(Vec<(*mut usize, usize)>);

impl Patches {
    /// Sets the word at `at` to `new`.
    ///
    /// # Safety
    /// `at` is a writable, aligned word of a description the title passed.
    unsafe fn set(&mut self, at: *mut usize, new: usize) {
        // SAFETY: as the caller says.
        unsafe {
            self.0.push((at, at.read()));
            at.write(new);
        }
    }
}

impl Drop for Patches {
    fn drop(&mut self) {
        for &(at, old) in self.0.iter().rev() {
            // SAFETY: written by `set` on the same call.
            unsafe { at.write(old) };
        }
    }
}

extern "system" fn ffxCreateContext(
    context: *mut *mut c_void,
    desc: *mut u8,
    _alloc: *const c_void,
) -> u32 {
    let Some(api) = api() else { return ERROR };
    let Some(device) = external::host_device() else {
        return ERROR;
    };
    if context.is_null() || desc.is_null() {
        return ERROR_PARAMETER;
    }
    let mut patches = Patches::default();
    let mut backend = [CREATE_BACKEND_DX12, 0, device as u64];
    let mut has_backend = false;
    let mut last = desc;
    let mut previous: *mut u8 = std::ptr::null_mut();
    let mut node = desc;
    for _ in 0..32 {
        if node.is_null() {
            break;
        }
        // SAFETY: a title description: type, then the next one.
        let (ty, next) = unsafe {
            (
                node.cast::<u64>().read_unaligned(),
                node.add(8).cast::<*mut u8>().read_unaligned(),
            )
        };
        if ty == CREATE_BACKEND_DX12 {
            has_backend = true;
            unsafe { patches.set(node.add(16).cast(), device as usize) };
        }
        if ty == DESC_OVERRIDE_VERSION && !previous.is_null() {
            tracing::info!(
                "FidelityFX: the title's version override is not passed to the host DLL"
            );
            // SAFETY: the previous description's next-pointer word.
            unsafe { patches.set(previous.add(8).cast(), next as usize) };
        } else {
            previous = node;
        }
        last = node;
        node = next;
    }
    if !has_backend {
        tracing::info!("FidelityFX: no backend description from the title; adding the host device");
        // SAFETY: the last description's next-pointer word; `backend` lives
        // through the call.
        unsafe { patches.set(last.add(8).cast(), backend.as_mut_ptr() as usize) };
    }
    // SAFETY: the PC DLL's export, with a description the title wrote and
    // we patched.
    let code = unsafe { (api.create)(context, desc, std::ptr::null()) };
    drop(patches);
    tracing::info!(code, "ffxCreateContext on the host DLL");
    code
}
extern "system" fn ffxDestroyContext(context: *mut *mut c_void, _: *const c_void) -> u32 {
    let Some(api) = api() else { return ERROR };
    external::finish_submitted();
    unsafe { (api.destroy)(context, std::ptr::null()) }
}
extern "system" fn ffxConfigure(c: *mut *mut c_void, d: *mut u8) -> u32 {
    let Some(api) = api() else { return ERROR };
    unsafe { (api.configure)(c, d) }
}
extern "system" fn ffxQuery(c: *mut *mut c_void, d: *mut u8) -> u32 {
    let Some(api) = api() else { return ERROR };
    if d.is_null() {
        return ERROR_PARAMETER;
    }
    // The SDK GetVersions structure carries the effect id, then the DX12 device.
    let mut p = Patches::default();
    if unsafe { d.cast::<u64>().read_unaligned() } == 4 {
        let Some(dev) = external::host_device() else {
            return ERROR;
        };
        unsafe { p.set(d.add(24).cast(), dev as usize) }
    }
    unsafe { (api.query)(c, d) }
}
/// Where a dispatch description keeps its command list, and its resources
/// (each `FfxApiResource`: pointer, 32-byte description, state; 48 bytes)
/// with whether the effect writes them.
const RESOURCE_SIZE: usize = 48;
const RESOURCE_STATE: usize = 40;
const COMMAND_LIST: usize = 16;
const UPSCALE: [(usize, bool); 7] = [
    (24, false),
    (24 + RESOURCE_SIZE, false),
    (24 + 2 * RESOURCE_SIZE, false),
    (24 + 3 * RESOURCE_SIZE, false),
    (24 + 4 * RESOURCE_SIZE, false),
    (24 + 5 * RESOURCE_SIZE, false),
    (24 + 6 * RESOURCE_SIZE, true),
];
const REACTIVE_MASK: [(usize, bool); 3] = [
    (24, false),
    (24 + RESOURCE_SIZE, false),
    (24 + 2 * RESOURCE_SIZE, true),
];

/// `ffxDispatch(context, desc)`: the title's command list and textures
/// become the host's for the call.
extern "system" fn ffxDispatch(context: *mut *mut c_void, desc: *mut u8) -> u32 {
    let Some(api) = api() else { return ERROR };
    if desc.is_null() {
        return ERROR_PARAMETER;
    }

    // SAFETY: a description: its type first.
    let ty = unsafe { desc.cast::<u64>().read_unaligned() };
    let resources: &[(usize, bool)] = match ty {
        DISPATCH_UPSCALE => &UPSCALE,
        DISPATCH_GENERATE_REACTIVE_MASK => &REACTIVE_MASK,
        _ => {
            // SAFETY: the PC DLL's export; nothing here names console objects.
            return unsafe { (api.dispatch)(context, desc) };
        }
    };
    // SAFETY: the command list's word of a dispatch description.
    let list = unsafe { desc.add(COMMAND_LIST).cast::<usize>().read_unaligned() };
    let mut code = ERROR_PARAMETER;
    let mut patches = Patches::default();
    let recorded = external::record(list as *const c_void, |pass| {
        // SAFETY: the words of a dispatch description the title passed,
        // aligned as the C structures are.
        unsafe {
            patches.set(desc.add(COMMAND_LIST).cast(), pass.command_list() as usize);
            for &(at, write) in resources {
                let slot = desc.add(at).cast::<usize>();
                let title = slot.read_unaligned();
                if title == 0 {
                    continue;
                }
                let declared = desc.add(at + RESOURCE_STATE).cast::<u32>().read_unaligned();
                let Some(state) = victory_gpu::streamline::plan::host_state(declared) else {
                    code = ERROR_PARAMETER;
                    return false;
                };
                match pass.texture(title as *const c_void, state, write) {
                    Some(host) => patches.set(slot, host as usize),
                    None => {
                        tracing::warn!(
                            slot = at,
                            resource = title,
                            "FidelityFX dispatch: not a texture of the title"
                        );
                        code = ERROR_PARAMETER;
                        return false;
                    }
                }
            }
            code = (api.dispatch)(context, desc);
            code == OK
        }
    });
    drop(patches);
    if !recorded {
        tracing::warn!(code, "FidelityFX dispatch did not record");
        return code;
    }

    code
}

pub(super) fn entry(index: usize) -> *const () {
    [
        ffxCreateContext as *const (),
        ffxDestroyContext as *const (),
        ffxConfigure as *const (),
        ffxQuery as *const (),
        ffxDispatch as *const (),
    ][index]
}
