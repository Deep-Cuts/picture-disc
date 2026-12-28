//! Rendering for a core that draws with OpenGL (SET_HW_RENDER), with no window: an EGL
//! context on Mesa's surfaceless platform, drawn by llvmpipe, into a framebuffer whose
//! pixels are read back after each frame. libEGL is loaded only when a core asks.

use std::ffi::{c_char, c_uint, c_void, CStr};
use std::sync::OnceLock;

/// retro_hw_context_type.
const OPENGL: u32 = 1;
const GLES2: u32 = 2;
const OPENGL_CORE: u32 = 3;
const GLES3: u32 = 4;
const GLES_VERSION: u32 = 5;

/// retro_hw_render_callback.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HwRenderCallback {
    pub context_type: u32,
    pub context_reset: Option<unsafe extern "C" fn()>,
    pub get_current_framebuffer: Option<unsafe extern "C" fn() -> usize>,
    pub get_proc_address: Option<unsafe extern "C" fn(*const c_char) -> *mut c_void>,
    pub depth: bool,
    pub stencil: bool,
    pub bottom_left_origin: bool,
    pub version_major: c_uint,
    pub version_minor: c_uint,
    pub cache_context: bool,
    pub context_destroy: Option<unsafe extern "C" fn()>,
    pub debug_context: bool,
}

const EGL_PLATFORM_SURFACELESS: u32 = 0x31DD;
const EGL_OPENGL_ES_API: u32 = 0x30A0;
const EGL_OPENGL_API: u32 = 0x30A2;
const EGL_NONE: i32 = 0x3038;
const EGL_MAJOR: i32 = 0x3098;
const EGL_MINOR: i32 = 0x30FB;
const EGL_PROFILE: i32 = 0x30FD;

const GL_FRAMEBUFFER: u32 = 0x8D40;
const GL_RENDERBUFFER: u32 = 0x8D41;
const GL_RGBA8: u32 = 0x8058;
const GL_DEPTH24_STENCIL8: u32 = 0x88F0;
const GL_COLOR_ATTACHMENT0: u32 = 0x8CE0;
const GL_DEPTH_STENCIL_ATTACHMENT: u32 = 0x821A;
const GL_FRAMEBUFFER_COMPLETE: u32 = 0x8CD5;
const GL_PIXEL_PACK_BUFFER: u32 = 0x88EB;
const GL_PACK_ALIGNMENT: u32 = 0x0D05;
const GL_PACK_ROW_LENGTH: u32 = 0x0D02;
const GL_RGBA: u32 = 0x1908;
const GL_UNSIGNED_BYTE: u32 = 0x1401;

type Proc = unsafe extern "C" fn(*const c_char) -> *mut c_void;

struct Gl {
    bind_framebuffer: unsafe extern "C" fn(u32, u32),
    bind_buffer: unsafe extern "C" fn(u32, u32),
    pixel_store: unsafe extern "C" fn(u32, i32),
    read_pixels: unsafe extern "C" fn(i32, i32, i32, i32, u32, u32, *mut c_void),
}

struct Context {
    gl: Gl,
    framebuffer: u32,
    width: u32,
    height: u32,
    bottom_left: bool,
}

static PROC: OnceLock<usize> = OnceLock::new();
static CONTEXT: OnceLock<Context> = OnceLock::new();

/// The context types drawn here.
pub fn offers(context_type: u32) -> bool {
    matches!(context_type, OPENGL | GLES2 | OPENGL_CORE | GLES3 | GLES_VERSION)
}

pub unsafe extern "C" fn current_framebuffer() -> usize {
    CONTEXT.get().map_or(0, |c| c.framebuffer as usize)
}

pub unsafe extern "C" fn proc_address(name: *const c_char) -> *mut c_void {
    match PROC.get() {
        Some(&p) => {
            // SAFETY: eglGetProcAddress, looked up in `start`.
            unsafe { std::mem::transmute::<usize, Proc>(p)(name) }
        }
        None => std::ptr::null_mut(),
    }
}

unsafe fn library(name: &CStr) -> Result<*mut c_void, String> {
    let handle = libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
    if handle.is_null() {
        return Err(format!("can't load {}", name.to_string_lossy()));
    }
    Ok(handle)
}

unsafe fn entry<T: Copy>(handle: *mut c_void, name: &CStr) -> Result<T, String> {
    let p = libc::dlsym(handle, name.as_ptr());
    if p.is_null() {
        return Err(format!("no {}", name.to_string_lossy()));
    }
    Ok(std::mem::transmute_copy::<*mut c_void, T>(&p))
}

unsafe fn gl<T: Copy>(name: &CStr) -> Result<T, String> {
    let p = proc_address(name.as_ptr());
    if p.is_null() {
        return Err(format!("no {}", name.to_string_lossy()));
    }
    Ok(std::mem::transmute_copy::<*mut c_void, T>(&p))
}

/// Make the context a core asked for, current on this thread, with a framebuffer of the
/// core's largest picture. Call once, then the core's context_reset.
///
/// # Safety
/// `asked` is the table the core gave.
pub unsafe fn start(asked: &HwRenderCallback, width: u32, height: u32) -> Result<(), String> {
    if CONTEXT.get().is_some() {
        return Ok(());
    }
    // llvmpipe on one thread of its own, and nothing kept between runs: a frame depends
    // on the game alone.
    for (key, value) in [
        (c"LIBGL_ALWAYS_SOFTWARE", c"1"),
        (c"GALLIUM_DRIVER", c"llvmpipe"),
        (c"LP_NUM_THREADS", c"0"),
        (c"MESA_SHADER_CACHE_DISABLE", c"true"),
    ] {
        libc::setenv(key.as_ptr(), value.as_ptr(), 1);
    }
    // libglvnd takes a GPU's own EGL first, and the variables above mean nothing to it: name
    // Mesa's, where a list of vendors has it.
    let mesa = c"/usr/share/glvnd/egl_vendor.d/50_mesa.json";
    if libc::access(mesa.as_ptr(), libc::R_OK) == 0 {
        libc::setenv(c"__EGL_VENDOR_LIBRARY_FILENAMES".as_ptr(), mesa.as_ptr(), 1);
    }
    let egl = library(c"libEGL.so.1")?;
    let get_proc: Proc = entry(egl, c"eglGetProcAddress")?;
    let _ = PROC.set(get_proc as usize);
    let display: unsafe extern "C" fn(u32, *mut c_void, *const isize) -> *mut c_void = gl(c"eglGetPlatformDisplay")?;
    let initialize: unsafe extern "C" fn(*mut c_void, *mut i32, *mut i32) -> u32 = entry(egl, c"eglInitialize")?;
    let bind_api: unsafe extern "C" fn(u32) -> u32 = entry(egl, c"eglBindAPI")?;
    let create: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *const i32) -> *mut c_void = entry(egl, c"eglCreateContext")?;
    let make_current: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void) -> u32 = entry(egl, c"eglMakeCurrent")?;
    let dpy = display(EGL_PLATFORM_SURFACELESS, std::ptr::null_mut(), std::ptr::null());
    if dpy.is_null() || initialize(dpy, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
        return Err("EGL has no surfaceless display".into());
    }
    let es = matches!(asked.context_type, GLES2 | GLES3 | GLES_VERSION);
    if bind_api(if es { EGL_OPENGL_ES_API } else { EGL_OPENGL_API }) == 0 {
        return Err("EGL refused the API".into());
    }
    let version = match asked.context_type {
        GLES2 => vec![EGL_MAJOR, 2],
        GLES3 => vec![EGL_MAJOR, 3],
        GLES_VERSION | OPENGL_CORE => {
            let mut v = vec![EGL_MAJOR, asked.version_major as i32, EGL_MINOR, asked.version_minor as i32];
            if asked.context_type == OPENGL_CORE {
                v.extend([EGL_PROFILE, 1]);
            }
            v
        }
        // A compatibility context, as new as Mesa gives.
        _ => Vec::new(),
    };
    let mut attributes = version;
    attributes.push(EGL_NONE);
    // EGL_NO_CONFIG_KHR and no surface: Mesa offers both.
    let context = create(dpy, std::ptr::null_mut(), std::ptr::null_mut(), attributes.as_ptr());
    if context.is_null() || make_current(dpy, std::ptr::null_mut(), std::ptr::null_mut(), context) == 0 {
        return Err("EGL made no context".into());
    }
    let gen_framebuffers: unsafe extern "C" fn(i32, *mut u32) = gl(c"glGenFramebuffers")?;
    let gen_renderbuffers: unsafe extern "C" fn(i32, *mut u32) = gl(c"glGenRenderbuffers")?;
    let bind_renderbuffer: unsafe extern "C" fn(u32, u32) = gl(c"glBindRenderbuffer")?;
    let storage: unsafe extern "C" fn(u32, u32, i32, i32) = gl(c"glRenderbufferStorage")?;
    let attach: unsafe extern "C" fn(u32, u32, u32, u32) = gl(c"glFramebufferRenderbuffer")?;
    let status: unsafe extern "C" fn(u32) -> u32 = gl(c"glCheckFramebufferStatus")?;
    let calls = Gl {
        bind_framebuffer: gl(c"glBindFramebuffer")?,
        bind_buffer: gl(c"glBindBuffer")?,
        pixel_store: gl(c"glPixelStorei")?,
        read_pixels: gl(c"glReadPixels")?,
    };
    let (mut framebuffer, mut buffers) = (0u32, [0u32; 2]);
    gen_framebuffers(1, &mut framebuffer);
    gen_renderbuffers(2, buffers.as_mut_ptr());
    (calls.bind_framebuffer)(GL_FRAMEBUFFER, framebuffer);
    for (buffer, format, at) in
        [(buffers[0], GL_RGBA8, GL_COLOR_ATTACHMENT0), (buffers[1], GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL_ATTACHMENT)]
    {
        bind_renderbuffer(GL_RENDERBUFFER, buffer);
        storage(GL_RENDERBUFFER, format, width as i32, height as i32);
        attach(GL_FRAMEBUFFER, at, GL_RENDERBUFFER, buffer);
    }
    if status(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE {
        return Err(format!("no {width}x{height} framebuffer"));
    }
    let _ = CONTEXT.set(Context { gl: calls, framebuffer, width, height, bottom_left: asked.bottom_left_origin });
    Ok(())
}

/// The frame the core just drew, as XRGB8888 rows from the top, into `out`. False when
/// there is no context or the size is past the framebuffer's.
pub fn read(width: u32, height: u32, out: &mut Vec<u8>) -> bool {
    let Some(c) = CONTEXT.get() else { return false };
    if width == 0 || height == 0 || width > c.width || height > c.height {
        return false;
    }
    let row = width as usize * 4;
    out.clear();
    out.resize(row * height as usize, 0);
    // SAFETY: the context is current on the thread the core draws on, and `out` holds
    // height rows of width RGBA pixels, tightly packed.
    unsafe {
        (c.gl.bind_framebuffer)(GL_FRAMEBUFFER, c.framebuffer);
        (c.gl.bind_buffer)(GL_PIXEL_PACK_BUFFER, 0);
        (c.gl.pixel_store)(GL_PACK_ALIGNMENT, 1);
        (c.gl.pixel_store)(GL_PACK_ROW_LENGTH, 0);
        (c.gl.read_pixels)(0, 0, width as i32, height as i32, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void);
    }
    to_xrgb(out, row, c.bottom_left);
    true
}

/// RGBA rows, bottom first when `flip`, to XRGB8888 (B, G, R, 0 in memory) top first.
fn to_xrgb(pixels: &mut [u8], row: usize, flip: bool) {
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        p[3] = 0;
    }
    if flip {
        let rows = pixels.len() / row;
        for y in 0..rows / 2 {
            let (top, bottom) = pixels.split_at_mut((rows - 1 - y) * row);
            top[y * row..(y + 1) * row].swap_with_slice(&mut bottom[..row]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::to_xrgb;

    #[test]
    fn a_frame_read_back_is_xrgb_from_the_top() {
        let mut px = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        to_xrgb(&mut px, 4, true);
        assert_eq!(px, [11, 10, 9, 0, 7, 6, 5, 0, 3, 2, 1, 0]);
    }
}
