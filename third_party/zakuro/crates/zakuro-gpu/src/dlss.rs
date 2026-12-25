//! [MIKADO] T120: NVIDIA DLSS Super Resolution for the top screen, through the Streamline bridge in dlss/dlss.cpp
//! (built by build.rs on Windows with the vulkan feature). Asked for by the frontend before the window's device is
//! made (`want`), set up with the device (`init`, the extensions, features and queues Streamline asks for,
//! `device_created`), and run by the renderer when the top screen goes up (raster::hardware). Without the bridge, the
//! DLLs, an RTX GPU or with DLSS off, `available` says no and nothing changes.

use std::ffi::{c_char, CStr};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};

#[cfg(feature = "vulkan")]
use ash::vk;

static WANTED: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);
static MODE: AtomicU8 = AtomicU8::new(1);
static PRESET: AtomicU8 = AtomicU8::new(0);
/// the top screen's size in the window, the output's, width << 32 | height.
static OUTPUT: AtomicU64 = AtomicU64::new(0);

/// the quality modes, their order in the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Dlaa = 0,
    Quality = 1,
    Balanced = 2,
    Performance = 3,
}

impl Mode {
    /// the share of the output's side the frame is drawn at.
    pub fn ratio(self) -> f32 {
        match self {
            Mode::Dlaa => 1.0,
            Mode::Quality => 2.0 / 3.0,
            Mode::Balanced => 0.58,
            Mode::Performance => 0.5,
        }
    }
}

/// asks for DLSS, before the window's device is made, and sets its mode and model (0 DLSS 4.5, preset M; 1 DLSS 4,
/// preset K), which can change at any time.
pub fn want(on: bool, mode: Mode, preset: u8) {
    WANTED.store(on, Ordering::Relaxed);
    MODE.store(mode as u8, Ordering::Relaxed);
    PRESET.store(preset.min(1), Ordering::Relaxed);
}

/// whether DLSS was asked for.
pub fn wanted() -> bool {
    WANTED.load(Ordering::Relaxed)
}

/// whether DLSS runs: asked for, and the device and the GPU took it.
pub fn available() -> bool {
    READY.load(Ordering::Relaxed)
}

pub fn mode() -> Mode {
    match MODE.load(Ordering::Relaxed) {
        0 => Mode::Dlaa,
        2 => Mode::Balanced,
        3 => Mode::Performance,
        _ => Mode::Quality,
    }
}

pub fn preset() -> u8 {
    PRESET.load(Ordering::Relaxed)
}

/// the top screen's size in the window, set by the frontend as the window changes.
pub fn set_output(width: u32, height: u32) {
    OUTPUT.store((width as u64) << 32 | height as u64, Ordering::Relaxed);
}

pub fn output() -> (u32, u32) {
    let both = OUTPUT.load(Ordering::Relaxed);
    ((both >> 32) as u32, both as u32)
}

/// the scale of the console's resolution DLSS draws the frame at for the output: the mode's share of the output's
/// height, in whole steps of 240 lines, as the renderer scales.
pub fn render_scale(fallback: u32) -> u32 {
    let (_, height) = output();
    if height == 0 {
        return fallback;
    }
    ((height as f32 * mode().ratio() / 240.0).round() as u32).clamp(1, 9)
}

#[cfg(all(mikado_dlss, feature = "vulkan"))]
mod bridge {
    use super::*;

    #[repr(C)]
    pub(crate) struct MkImage {
        pub image: vk::Image,
        pub view: vk::ImageView,
        pub format: u32,
        pub width: u32,
        pub height: u32,
    }

    extern "C" {
        pub fn mk_dlss_init(verbose: i32) -> bool;
        pub fn mk_dlss_instance_exts(out: *mut *const c_char, max: i32) -> i32;
        pub fn mk_dlss_device_exts(out: *mut *const c_char, max: i32) -> i32;
        pub fn mk_dlss_device_features(f12: *mut std::ffi::c_void, f13: *mut std::ffi::c_void);
        pub fn mk_dlss_queues(graphics: *mut u32, compute: *mut u32);
        pub fn mk_dlss_device_created(instance: vk::Instance, physical: vk::PhysicalDevice, device: vk::Device, family: u32) -> bool;
        pub fn mk_dlss_evaluate(
            cb: vk::CommandBuffer,
            color: *const MkImage,
            depth: *const MkImage,
            mv: *const MkImage,
            out: *const MkImage,
            jitter_x: f32,
            jitter_y: f32,
            reset: i32,
            mode: i32,
            preset: i32,
        ) -> bool;
    }
}

/// loads Streamline when DLSS is wanted, before the instance; whether it loaded.
pub(crate) fn init() -> bool {
    if !wanted() {
        return false;
    }
    #[cfg(all(mikado_dlss, feature = "vulkan"))]
    {
        let verbose = std::env::var_os("MIKADO_DLSS_LOG").is_some() as i32;
        // SAFETY: loads the DLLs next to the program, once
        unsafe { bridge::mk_dlss_init(verbose) }
    }
    #[cfg(not(all(mikado_dlss, feature = "vulkan")))]
    {
        log::warn!("DLSS isn't built into this program");
        false
    }
}

/// the extensions Streamline asks of the instance, or the device.
pub(crate) fn extensions(device: bool) -> Vec<*const c_char> {
    #[cfg(all(mikado_dlss, feature = "vulkan"))]
    {
        let mut out = [std::ptr::null(); 64];
        // SAFETY: out holds 64, the bridge writes at most that many of its own static strings
        let n = unsafe {
            if device {
                bridge::mk_dlss_device_exts(out.as_mut_ptr(), 64)
            } else {
                bridge::mk_dlss_instance_exts(out.as_mut_ptr(), 64)
            }
        };
        out[..n.max(0) as usize].to_vec()
    }
    #[cfg(not(all(mikado_dlss, feature = "vulkan")))]
    {
        let _ = device;
        Vec::new()
    }
}

/// adds the extensions Streamline asks for to a list, each once.
pub(crate) fn add_extensions(list: &mut Vec<*const c_char>, device: bool) {
    for extension in extensions(device) {
        // SAFETY: both are nul-terminated names, from Vulkan's headers and the bridge
        let name = unsafe { CStr::from_ptr(extension) };
        if !list.iter().any(|&have| unsafe { CStr::from_ptr(have) } == name) {
            list.push(extension);
        }
    }
}

/// ORs the device features Streamline asks for into these.
#[cfg(feature = "vulkan")]
pub(crate) fn device_features(f12: &mut vk::PhysicalDeviceVulkan12Features, f13: &mut vk::PhysicalDeviceVulkan13Features) {
    #[cfg(mikado_dlss)]
    // SAFETY: the structures are Vulkan's own, the bridge ORs their booleans
    unsafe {
        bridge::mk_dlss_device_features((f12 as *mut vk::PhysicalDeviceVulkan12Features).cast(), (f13 as *mut vk::PhysicalDeviceVulkan13Features).cast());
    }
    #[cfg(not(mikado_dlss))]
    let _ = (f12, f13);
}

/// the extra graphics and compute queues Streamline needs in the family.
pub(crate) fn queues() -> (u32, u32) {
    #[cfg(all(mikado_dlss, feature = "vulkan"))]
    {
        let (mut graphics, mut compute) = (0, 0);
        // SAFETY: two counts written
        unsafe { bridge::mk_dlss_queues(&mut graphics, &mut compute) };
        (graphics, compute)
    }
    #[cfg(not(all(mikado_dlss, feature = "vulkan")))]
    (0, 0)
}

/// hands the device to Streamline; whether DLSS runs on it.
#[cfg(feature = "vulkan")]
pub(crate) fn device_created(instance: vk::Instance, physical: vk::PhysicalDevice, device: vk::Device, family: u32) -> bool {
    #[cfg(mikado_dlss)]
    {
        // SAFETY: handles of a live device made with what Streamline asked for
        let ready = unsafe { bridge::mk_dlss_device_created(instance, physical, device, family) };
        READY.store(ready, Ordering::Relaxed);
        ready
    }
    #[cfg(not(mikado_dlss))]
    {
        let _ = (instance, physical, device, family);
        false
    }
}

/// an image for DLSS, in the general layout.
#[cfg(feature = "vulkan")]
#[derive(Clone, Copy)]
pub(crate) struct Image {
    pub image: vk::Image,
    pub view: vk::ImageView,
    pub format: vk::Format,
    pub width: u32,
    pub height: u32,
}

/// records DLSS into the command buffer: colour, depth and motion vectors at render size, the output at output size,
/// the jitter in render pixels. Whether it did.
#[cfg(feature = "vulkan")]
pub(crate) fn evaluate(cb: vk::CommandBuffer, color: Image, depth: Image, mv: Image, out: Image, jitter: (f32, f32), reset: bool) -> bool {
    #[cfg(mikado_dlss)]
    {
        let image = |i: Image| bridge::MkImage { image: i.image, view: i.view, format: i.format.as_raw() as u32, width: i.width, height: i.height };
        let (c, d, m, o) = (image(color), image(depth), image(mv), image(out));
        // SAFETY: live images in the general layout, a command buffer being recorded
        unsafe { bridge::mk_dlss_evaluate(cb, &c, &d, &m, &o, jitter.0, jitter.1, reset as i32, mode() as i32, preset() as i32) }
    }
    #[cfg(not(mikado_dlss))]
    {
        let _ = (cb, color, depth, mv, out, jitter, reset);
        false
    }
}

/// the Halton (2, 3) sequence, centred: the sub-pixel jitter of a frame, in pixels, in -0.5 .. 0.5.
pub fn jitter(frame: u64) -> (f32, f32) {
    let halton = |mut index: u64, base: u64| {
        let (mut f, mut r) = (1.0f32, 0.0f32);
        while index > 0 {
            f /= base as f32;
            r += f * (index % base) as f32;
            index /= base;
        }
        r
    };
    // 32 phases, as DLSS's guide asks for at these ratios
    let i = frame % 32 + 1;
    (halton(i, 2) - 0.5, halton(i, 3) - 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_jitter_stays_within_a_pixel_and_moves() {
        let points: Vec<(f32, f32)> = (0..32).map(jitter).collect();
        assert!(points.iter().all(|&(x, y)| (-0.5..0.5).contains(&x) && (-0.5..0.5).contains(&y)));
        assert_ne!(points[0], points[1]);
        assert_eq!(jitter(0), jitter(32));
    }

    #[test]
    fn the_render_scale_follows_the_mode() {
        set_output(3600, 2160);
        want(true, Mode::Dlaa, 0);
        assert_eq!(render_scale(3), 9);
        want(true, Mode::Quality, 0);
        assert_eq!(render_scale(3), 6);
        want(true, Mode::Performance, 0);
        assert_eq!(render_scale(3), 5);
        want(false, Mode::Quality, 0);
        set_output(0, 0);
    }
}
