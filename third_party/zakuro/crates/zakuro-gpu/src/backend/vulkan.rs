//! Vulkan presentation backend.

use std::ffi::CStr;
use std::mem::ManuallyDrop;
use std::sync::Arc;

use ash::vk;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use super::vulkan_overlay::OverlayPainter;
use super::{place, FLOAT_PAD, GpuScreen, Overlay, PresentError, Presenter, ScreenFilter, ScreenImage, ScreenLayout, ScreenOrientation, PieceSource, Shown, Stereo, StereoMode, Viewport};
use crate::raster::hardware::{can_render, render_device};
use crate::SharedDevice;

const VERTEX_SPIRV: &[u8] = include_bytes!("../../shaders/present.vert.spv");
const FRAGMENT_SPIRV: &[u8] = include_bytes!("../../shaders/present.frag.spv");
const STEREO_FRAGMENT_SPIRV: &[u8] = include_bytes!("../../shaders/present_stereo.frag.spv");
/// [MIKADO] HUD: a piece of the bottom screen floating over the top one.
const FLOAT_FRAGMENT_SPIRV: &[u8] = include_bytes!("../../shaders/float.frag.spv");
/// [MIKADO] HUD: the bytes of float.frag's push constants past the vertex
/// shader's: where it samples, its bounds, a texel, how far faded in, the
/// shadow, the backing and room to spare.
const FLOAT_CONSTANTS: u32 = 96;
/// [MIKADO] HUD: the top screen's scene behind a page laid out anew, and the
/// bytes of its push constants past the vertex shader's.
const SCENE_FRAGMENT_SPIRV: &[u8] = include_bytes!("../../shaders/scene.frag.spv");
const SCENE_CONSTANTS: u32 = 48;
/// [MIKADO] HUD: the pictures pieces come from, a descriptor set each a
/// frame: the bottom screen's, the top screen's parts over its scene, and
/// the scene.
const FLOAT_SETS: usize = 7;
const SCENE_SET: usize = 5;
/// [MIKADO] HUD: the one for the window's kept picture.
const KEPT_SET: usize = 6;
const KEPT_FRAGMENT_SPIRV: &[u8] = include_bytes!("../../shaders/kept.frag.spv");
// [MIKADO] HUD: a floating piece's room, shadow, density and plate are
// backend's FLOAT_* constants, shared with hudatlas

/// byte offset of the vertex shader's push constants
const VERT_CONSTANTS_OFFSET: u32 = 0;

/// byte offset of the fragment shader's push constants
const FRAG_CONSTANTS_OFFSET: u32 = 16;

/// the bytes of push constants the fragment shader reads: where the screen
/// lies in its image, the bounds its samples keep in and the filter, and
/// for 3D how the eyes show and the right eye's place in its image.
const CONSTANTS: u32 = 36;
const STEREO_CONSTANTS: u32 = 80;

/// how many frames may be recorded before waiting on the oldest.
const FRAMES_IN_FLIGHT: usize = 2;

/// a whole image, as the area of it a screen takes and the bounds its
/// samples keep within, for the fragment shader.
const WHOLE: [f32; 8] = [0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0];

/// what a screen is drawn from in a frame.
#[derive(Clone, Copy)]
enum Source {
    Nothing,
    /// the image of its own the presenter uploads pixels to.
    Own,
    /// an image of the renderer's, on the device they share.
    Gpu(GpuScreen),
}

pub(super) fn fail(message: impl Into<String>) -> PresentError {
    PresentError::Backend(message.into())
}

pub(super) fn vk_fail(context: &str) -> impl Fn(vk::Result) -> PresentError + '_ {
    move |error| PresentError::Backend(format!("{context}: {error}"))
}

/// everything belonging to one emulated screen.
struct Screen {
    width: u32,
    height: u32,
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
    staging: vk::Buffer,
    staging_memory: vk::DeviceMemory,
    staging_mapping: *mut u8,
    staging_size: vk::DeviceSize,
    descriptor: vk::DescriptorSet,
    /// false until the image has been transitioned out of UNDEFINED.
    initialized: bool,
    /// set when new pixels were written into the staging buffer this frame.
    dirty: bool,
    /// the image holds what the screen showed last, not one of the renderer's.
    showing: bool,
}

/// [MIKADO] HUD: what a presenter with no window draws into, and the buffer
/// its picture is read back through, see VulkanPresenter::offscreen.
struct Offscreen {
    image: vk::Image,
    memory: vk::DeviceMemory,
    buffer: vk::Buffer,
    buffer_memory: vk::DeviceMemory,
    mapping: *const u8,
}

/// [MIKADO] HUD: a picture the window showed, to hold while the page changes.
struct Kept {
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
    filled: std::cell::Cell<bool>,
}

pub struct VulkanPresenter {
    _entry: ash::Entry,
    instance: ash::Instance,
    surface_instance: ash::khr::surface::Instance,
    surface: vk::SurfaceKHR,

    physical_device: vk::PhysicalDevice,
    memory_properties: vk::PhysicalDeviceMemoryProperties,
    device: ash::Device,
    queue_family: u32,
    queue: vk::Queue,

    swapchain_device: ash::khr::swapchain::Device,
    swapchain: vk::SwapchainKHR,
    surface_format: vk::SurfaceFormatKHR,
    extent: vk::Extent2D,
    images: Vec<vk::Image>,
    image_views: Vec<vk::ImageView>,
    framebuffers: Vec<vk::Framebuffer>,
    /// [MIKADO] HUD: the window's last picture and the one held while the
    /// page changes, by turns; none where the window's can't be copied.
    kept: Vec<Kept>,
    /// which of the two takes the window's pictures, and the turns seen.
    latest: std::cell::Cell<usize>,
    turns: std::cell::Cell<u32>,

    render_pass: vk::RenderPass,
    descriptor_layout: vk::DescriptorSetLayout,
    descriptor_pool: vk::DescriptorPool,
    pipeline_layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    /// what draws the top screen's two pictures in one, for 3D in red and
    /// cyan or on alternate rows, with a set per frame in flight.
    stereo_layout: vk::DescriptorSetLayout,
    stereo_pipeline_layout: vk::PipelineLayout,
    stereo_pipeline: vk::Pipeline,
    stereo_sets: Vec<vk::DescriptorSet>,
    /// [MIKADO] HUD: what draws floating pieces, blended over the top
    /// screen, with its own sets, a picture and a sampler, per frame.
    float_layout: vk::DescriptorSetLayout,
    float_pool: vk::DescriptorPool,
    float_pipeline_layout: vk::PipelineLayout,
    float_pipeline: vk::Pipeline,
    float_sets: Vec<vk::DescriptorSet>,
    /// [MIKADO] HUD: draws the scene behind a page laid out anew.
    scene_pipeline_layout: vk::PipelineLayout,
    scene_pipeline: vk::Pipeline,
    /// [MIKADO] HUD: draws the page held while the next one comes.
    kept_pipeline_layout: vk::PipelineLayout,
    kept_pipeline: vk::Pipeline,
    sampler: vk::Sampler,
    /// a set per frame in flight and screen, pointed at the renderer's
    /// images when screens are drawn straight from them.
    gpu_sets: Vec<[vk::DescriptorSet; 3]>,
    /// the device and instance, when the renderer draws on them too, which
    /// go with the last of the two rather than with this.
    shared: Option<Arc<SharedDevice>>,
    /// whether a present waits for the display, as FIFO does.
    waits: bool,
    /// [MIKADO] T021: V-Sync, FIFO, rather than mailbox or immediate.
    vsync: bool,

    command_pool: vk::CommandPool,
    command_buffers: Vec<vk::CommandBuffer>,
    image_available: Vec<vk::Semaphore>,
    render_finished: Vec<vk::Semaphore>,
    in_flight: Vec<vk::Fence>,
    frame: usize,

    /// the top screen, the bottom one and the top one's picture for the
    /// right eye.
    screens: [Screen; 3],
    /// what is drawn over the screens, none only while being dropped.
    overlay: Option<OverlayPainter>,
    window: (u32, u32),
    arrangement: ScreenLayout,
    orientation: ScreenOrientation,
    top_width: f32,
    filter: ScreenFilter,
    integer: bool,
    stereo: Stereo,
    /// set when the swapchain no longer matches the window.
    stale: bool,
    /// [MIKADO] HUD: with no window, what it draws into.
    offscreen: Option<Offscreen>,
}

impl VulkanPresenter {
    pub fn new(
        window: &(impl HasDisplayHandle + HasWindowHandle),
        size: (u32, u32),
    ) -> Result<VulkanPresenter, PresentError> {
        let entry = crate::instance::entry()
            .map_err(|e| fail(format!("no Vulkan loader: {e}")))?;

        let display = window
            .display_handle()
            .map_err(|e| fail(format!("no display handle: {e}")))?;
        let window_handle = window
            .window_handle()
            .map_err(|e| fail(format!("no window handle: {e}")))?;

        // 1.3, which the renderer needs to share the device
        let application = vk::ApplicationInfo::default()
            .application_name(c"Zakuro")
            .application_version(vk::make_api_version(0, 0, 1, 0))
            .engine_name(c"Zakuro")
            .api_version(vk::API_VERSION_1_3);

        let mut extensions = ash_window::enumerate_required_extensions(display.as_raw())
            .map_err(vk_fail("querying surface extensions"))?
            .to_vec();
        // [MIKADO] T120: Streamline, when DLSS is wanted, loaded before the
        // instance, with the extensions it asks for
        if crate::dlss::init() {
            crate::dlss::add_extensions(&mut extensions, false);
        }

        let instance = crate::instance::new(&entry, &application, &extensions)
            .map_err(vk_fail("creating the instance"))?;

        let surface_instance = ash::khr::surface::Instance::new(&entry, &instance);
        let surface = unsafe {
            ash_window::create_surface(
                &entry,
                &instance,
                display.as_raw(),
                window_handle.as_raw(),
                None,
            )
        }
        .map_err(vk_fail("creating the surface"))?;

        let (physical_device, queue_family) =
            pick_device(&instance, &surface_instance, surface)?;

        let properties = unsafe { instance.get_physical_device_properties(physical_device) };
        let name = unsafe { CStr::from_ptr(properties.device_name.as_ptr()) };

        let memory_properties =
            unsafe { instance.get_physical_device_memory_properties(physical_device) };

        // the renderer draws on this device too when it can, so the screens
        // it draws are shown from its images rather than copied out and up
        // again, ZAKURO_COPY_SCREENS keeps the copies
        let copy = std::env::var_os("ZAKURO_COPY_SCREENS").is_some();
        let swapchain_extension = [ash::khr::swapchain::NAME.as_ptr()];
        let shared = if copy || !can_render(&instance, physical_device, queue_family) {
            None
        } else {
            render_device(&entry, &instance, physical_device, queue_family, &swapchain_extension)
                .inspect_err(|error| log::warn!("could not make a device to share with the renderer, {error}"))
                .ok()
                .map(Arc::new)
        };
        // not destroyed on the way out of a failure below, which leaves what
        // was made from it, as everything else here does
        let shared = ManuallyDrop::new(shared);
        let device = match shared.as_deref() {
            Some(shared) => shared.device.clone(),
            None => {
                let priorities = [1.0f32];
                let queue_info = [vk::DeviceQueueCreateInfo::default()
                    .queue_family_index(queue_family)
                    .queue_priorities(&priorities)];
                let mut extensions = swapchain_extension.to_vec();
                extensions.extend(crate::instance::portability_subset(&instance, physical_device).map(CStr::as_ptr));
                let device_info = vk::DeviceCreateInfo::default()
                    .queue_create_infos(&queue_info)
                    .enabled_extension_names(&extensions);
                unsafe { instance.create_device(physical_device, &device_info, None) }
                    .map_err(vk_fail("creating the device"))?
            }
        };
        let queue = unsafe { device.get_device_queue(queue_family, 0) };
        let sharing = if shared.is_some() { ", the renderer's device too" } else { "" };
        log::info!("Vulkan on {}{sharing}", name.to_string_lossy());

        let surface_format = choose_format(&surface_instance, physical_device, surface)?;
        let device = Opened { entry, instance, surface_instance, surface, physical_device, queue_family, memory_properties, shared, device, queue, surface_format };
        VulkanPresenter::assemble(device, size)
    }

    /// [MIKADO] HUD: a presenter with no window, on a device the renderer
    /// shares, whose pictures are read back: what the game's window would
    /// show, for looking at the single-screen layouts without one.
    pub fn offscreen(size: (u32, u32)) -> Result<VulkanPresenter, PresentError> {
        let shared = Arc::new(SharedDevice::new().map_err(fail)?);
        let (entry, instance, device) = (shared._entry.clone(), shared.instance.clone(), shared.device.clone());
        let opened = Opened {
            surface_instance: ash::khr::surface::Instance::new(&entry, &instance),
            surface: vk::SurfaceKHR::null(),
            physical_device: shared.physical,
            queue_family: shared.family,
            memory_properties: unsafe { instance.get_physical_device_memory_properties(shared.physical) },
            queue: shared.queue,
            surface_format: vk::SurfaceFormatKHR { format: vk::Format::B8G8R8A8_UNORM, color_space: vk::ColorSpaceKHR::SRGB_NONLINEAR },
            entry,
            instance,
            device,
            shared: ManuallyDrop::new(Some(shared)),
        };
        VulkanPresenter::assemble(opened, size)
    }

    /// what draws the screens, on a device opened for a window or for none.
    fn assemble(opened: Opened, size: (u32, u32)) -> Result<VulkanPresenter, PresentError> {
        let Opened { entry, instance, surface_instance, surface, physical_device, queue_family, memory_properties, shared, device, queue, surface_format } = opened;
        let swapchain_device = ash::khr::swapchain::Device::new(&instance, &device);
        // [MIKADO] HUD: with no window the picture is copied out, not shown
        let shown_in = if surface == vk::SurfaceKHR::null() { vk::ImageLayout::TRANSFER_SRC_OPTIMAL } else { vk::ImageLayout::PRESENT_SRC_KHR };
        let render_pass = create_render_pass(&device, surface_format.format, shown_in)?;

        let descriptor_layout = create_descriptor_layout(&device, 1)?;
        let (pipeline_layout, pipeline) =
            create_pipeline(&device, render_pass, descriptor_layout, FRAGMENT_SPIRV, CONSTANTS)?;
        let stereo_layout = create_descriptor_layout(&device, 2)?;
        let (stereo_pipeline_layout, stereo_pipeline) =
            create_pipeline(&device, render_pass, stereo_layout, STEREO_FRAGMENT_SPIRV, STEREO_CONSTANTS)?;
        // [MIKADO] HUD
        let float_layout = unsafe {
            let bindings = [
                vk::DescriptorSetLayoutBinding::default()
                    .binding(0)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT),
                vk::DescriptorSetLayoutBinding::default()
                    .binding(1)
                    .descriptor_type(vk::DescriptorType::SAMPLER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT),
                vk::DescriptorSetLayoutBinding::default()
                    .binding(2)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT),
            ];
            device.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings), None)
        }
        .map_err(vk_fail("creating the descriptor set layout"))?;
        let (float_pipeline_layout, float_pipeline) =
            create_pipeline_blended(&device, render_pass, float_layout, FLOAT_FRAGMENT_SPIRV, FLOAT_CONSTANTS, true)?;
        let (scene_pipeline_layout, scene_pipeline) =
            create_pipeline_blended(&device, render_pass, float_layout, SCENE_FRAGMENT_SPIRV, SCENE_CONSTANTS, false)?;
        let (kept_pipeline_layout, kept_pipeline) =
            create_pipeline_blended(&device, render_pass, float_layout, KEPT_FRAGMENT_SPIRV, 4, true)?;
        let float_pool = unsafe {
            let sets = (FRAMES_IN_FLIGHT * FLOAT_SETS) as u32;
            let sizes = [
                vk::DescriptorPoolSize::default().ty(vk::DescriptorType::SAMPLED_IMAGE).descriptor_count(2 * sets),
                vk::DescriptorPoolSize::default().ty(vk::DescriptorType::SAMPLER).descriptor_count(sets),
            ];
            device.create_descriptor_pool(&vk::DescriptorPoolCreateInfo::default().pool_sizes(&sizes).max_sets(sets), None)
        }
        .map_err(vk_fail("creating the descriptor pool"))?;
        let float_sets = unsafe {
            let layouts = [float_layout; FRAMES_IN_FLIGHT * FLOAT_SETS];
            device.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(float_pool).set_layouts(&layouts))
        }
        .map_err(vk_fail("allocating descriptor sets"))?;
        let srgb = matches!(surface_format.format, vk::Format::B8G8R8A8_SRGB | vk::Format::R8G8B8A8_SRGB);
        let overlay = OverlayPainter::new(&device, render_pass, FRAMES_IN_FLIGHT, srgb)?;

        let sampler = unsafe {
            device.create_sampler(
                &vk::SamplerCreateInfo::default()
                    // linear, the screens come drawn at up to four times the
                    // console's resolution and get shrunk as often as grown
                    .mag_filter(vk::Filter::LINEAR)
                    .min_filter(vk::Filter::LINEAR)
                    .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE),
                None,
            )
        }
        .map_err(vk_fail("creating the sampler"))?;

        let descriptor_pool = unsafe {
            // a screen whose size changes is made again before the old one
            // goes and gives its set back, so there is room for both, then
            // the sets for the renderer's images and the 3D sets, which hold
            // two pictures each
            let sets = 6 + 4 * FRAMES_IN_FLIGHT as u32;
            let sizes = [vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(6 + 5 * FRAMES_IN_FLIGHT as u32)];
            device.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET)
                    .pool_sizes(&sizes)
                    .max_sets(sets),
                None,
            )
        }
        .map_err(vk_fail("creating the descriptor pool"))?;

        let gpu_sets = unsafe {
            let layouts = [descriptor_layout; 3 * FRAMES_IN_FLIGHT];
            device.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(descriptor_pool)
                    .set_layouts(&layouts),
            )
        }
        .map_err(vk_fail("allocating descriptor sets"))?
        .chunks(3)
        .map(|sets| [sets[0], sets[1], sets[2]])
        .collect();
        let stereo_sets = unsafe {
            let layouts = [stereo_layout; FRAMES_IN_FLIGHT];
            device.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(descriptor_pool)
                    .set_layouts(&layouts),
            )
        }
        .map_err(vk_fail("allocating descriptor sets"))?;

        let command_pool = unsafe {
            device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .queue_family_index(queue_family)
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                None,
            )
        }
        .map_err(vk_fail("creating the command pool"))?;

        let command_buffers = unsafe {
            device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(command_pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(FRAMES_IN_FLIGHT as u32),
            )
        }
        .map_err(vk_fail("allocating command buffers"))?;

        let mut image_available = Vec::with_capacity(FRAMES_IN_FLIGHT);
        let mut render_finished = Vec::with_capacity(FRAMES_IN_FLIGHT);
        let mut in_flight = Vec::with_capacity(FRAMES_IN_FLIGHT);
        for _ in 0..FRAMES_IN_FLIGHT {
            let semaphore_info = vk::SemaphoreCreateInfo::default();
            image_available.push(
                unsafe { device.create_semaphore(&semaphore_info, None) }
                    .map_err(vk_fail("creating a semaphore"))?,
            );
            render_finished.push(
                unsafe { device.create_semaphore(&semaphore_info, None) }
                    .map_err(vk_fail("creating a semaphore"))?,
            );
            in_flight.push(
                unsafe {
                    device.create_fence(
                        // signalled, so the first frame does not wait forever.
                        &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                        None,
                    )
                }
                .map_err(vk_fail("creating a fence"))?,
            );
        }

        // the screens start at their native sizes, upload grows them if a
        // title ever reports something different.
        let screens = [
            Screen::new(
                &device,
                &memory_properties,
                descriptor_pool,
                descriptor_layout,
                sampler,
                400,
                240,
            )?,
            Screen::new(
                &device,
                &memory_properties,
                descriptor_pool,
                descriptor_layout,
                sampler,
                320,
                240,
            )?,
            Screen::new(
                &device,
                &memory_properties,
                descriptor_pool,
                descriptor_layout,
                sampler,
                400,
                240,
            )?,
        ];

        let mut presenter = VulkanPresenter {
            _entry: entry,
            instance,
            surface_instance,
            surface,
            physical_device,
            memory_properties,
            device,
            queue_family,
            queue,
            swapchain_device,
            swapchain: vk::SwapchainKHR::null(),
            surface_format,
            extent: vk::Extent2D {
                width: size.0,
                height: size.1,
            },
            images: Vec::new(),
            image_views: Vec::new(),
            framebuffers: Vec::new(),
            kept: Vec::new(),
            latest: std::cell::Cell::new(0),
            turns: std::cell::Cell::new(0),
            render_pass,
            descriptor_layout,
            descriptor_pool,
            pipeline_layout,
            pipeline,
            stereo_layout,
            stereo_pipeline_layout,
            stereo_pipeline,
            stereo_sets,
            float_layout,
            float_pool,
            float_pipeline_layout,
            float_pipeline,
            float_sets,
            scene_pipeline_layout,
            scene_pipeline,
            kept_pipeline_layout,
            kept_pipeline,
            sampler,
            gpu_sets,
            shared: ManuallyDrop::into_inner(shared),
            waits: true,
            vsync: true,
            command_pool,
            command_buffers,
            image_available,
            render_finished,
            in_flight,
            frame: 0,
            screens,
            overlay: Some(overlay),
            window: size,
            arrangement: ScreenLayout::default(),
            orientation: ScreenOrientation::default(),
            top_width: super::TOP_WIDTH,
            filter: ScreenFilter::default(),
            integer: false,
            stereo: Stereo::default(),
            stale: false,
            offscreen: None,
        };

        presenter.build_swapchain()?;
        Ok(presenter)
    }

    /// [MIKADO] HUD: what a presenter with no window draws into, at the size
    /// asked for last.
    fn build_offscreen(&mut self) -> Result<(), PresentError> {
        self.destroy_swapchain_resources();
        let (width, height) = self.window;
        self.extent = vk::Extent2D { width, height };
        // SAFETY: plain object creation, nothing drawn is in flight, the
        // caller waited for the device or this is the first
        unsafe {
            let image = self
                .device
                .create_image(
                    &vk::ImageCreateInfo::default()
                        .image_type(vk::ImageType::TYPE_2D)
                        .format(self.surface_format.format)
                        .extent(vk::Extent3D { width, height, depth: 1 })
                        .mip_levels(1)
                        .array_layers(1)
                        .samples(vk::SampleCountFlags::TYPE_1)
                        .tiling(vk::ImageTiling::OPTIMAL)
                        .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC),
                    None,
                )
                .map_err(vk_fail("creating the picture"))?;
            let bound = |requirements: vk::MemoryRequirements, flags| {
                let index = find_memory_type(&self.memory_properties, requirements.memory_type_bits, flags).ok_or_else(|| fail("no memory for the picture"))?;
                self.device
                    .allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(requirements.size).memory_type_index(index), None)
                    .map_err(vk_fail("allocating the picture"))
            };
            let memory = bound(self.device.get_image_memory_requirements(image), vk::MemoryPropertyFlags::DEVICE_LOCAL)?;
            self.device.bind_image_memory(image, memory, 0).map_err(vk_fail("binding the picture"))?;
            let size = u64::from(width) * u64::from(height) * 4;
            let buffer = self
                .device
                .create_buffer(&vk::BufferCreateInfo::default().size(size).usage(vk::BufferUsageFlags::TRANSFER_DST), None)
                .map_err(vk_fail("creating the picture's buffer"))?;
            let buffer_memory = bound(
                self.device.get_buffer_memory_requirements(buffer),
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            )?;
            self.device.bind_buffer_memory(buffer, buffer_memory, 0).map_err(vk_fail("binding the picture's buffer"))?;
            let mapping = self
                .device
                .map_memory(buffer_memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())
                .map_err(vk_fail("mapping the picture's buffer"))? as *const u8;
            let range = vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(1).layer_count(1);
            let view = self
                .device
                .create_image_view(
                    &vk::ImageViewCreateInfo::default().image(image).view_type(vk::ImageViewType::TYPE_2D).format(self.surface_format.format).subresource_range(range),
                    None,
                )
                .map_err(vk_fail("creating the picture's view"))?;
            let framebuffer = self
                .device
                .create_framebuffer(&vk::FramebufferCreateInfo::default().render_pass(self.render_pass).attachments(&[view]).width(width).height(height).layers(1), None)
                .map_err(vk_fail("creating a framebuffer"))?;
            self.images.push(image);
            self.image_views.push(view);
            self.framebuffers.push(framebuffer);
            self.offscreen = Some(Offscreen { image, memory, buffer, buffer_memory, mapping });
        }
        self.build_kept()?;
        self.stale = false;
        Ok(())
    }

    /// [MIKADO] HUD: the pictures the window's go into for a page to hold, as
    /// big as it.
    fn build_kept(&mut self) -> Result<(), PresentError> {
        let vk::Extent2D { width, height } = self.extent;
        if width == 0 || height == 0 {
            return Ok(());
        }
        let range = vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(1).layer_count(1);
        for _ in 0..2 {
            // SAFETY: plain object creation
            unsafe {
                let info = vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(self.surface_format.format)
                    .extent(vk::Extent3D { width, height, depth: 1 })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED);
                let image = self.device.create_image(&info, None).map_err(vk_fail("creating the kept picture"))?;
                let requirements = self.device.get_image_memory_requirements(image);
                let index = find_memory_type(&self.memory_properties, requirements.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL)
                    .ok_or_else(|| fail("no memory for the kept picture"))?;
                let memory = self
                    .device
                    .allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(requirements.size).memory_type_index(index), None)
                    .map_err(vk_fail("allocating the kept picture"))?;
                self.device.bind_image_memory(image, memory, 0).map_err(vk_fail("binding the kept picture"))?;
                let view = self
                    .device
                    .create_image_view(
                        &vk::ImageViewCreateInfo::default().image(image).view_type(vk::ImageViewType::TYPE_2D).format(self.surface_format.format).subresource_range(range),
                        None,
                    )
                    .map_err(vk_fail("creating the kept picture's view"))?;
                self.kept.push(Kept { image, memory, view, filled: std::cell::Cell::new(false) });
            }
        }
        Ok(())
    }

    /// [MIKADO] HUD: how much of the page held shows over this picture, and
    /// which of the kept ones it is, none between two pages.
    fn held_page(&self) -> Option<(f32, &Kept)> {
        let (turns, left) = super::page_turning();
        if turns != self.turns.replace(turns) {
            // what the window showed last is the one to hold from now on
            self.latest.set(1 - self.latest.get());
        }
        let held = self.kept.get(1 - self.latest.get()).filter(|kept| kept.filled.get());
        left.zip(held)
    }

    /// [MIKADO] HUD: keeps the window's picture, just drawn.
    fn keep(&self, command_buffer: vk::CommandBuffer, image: vk::Image) {
        let Some(kept) = self.kept.get(self.latest.get()).filter(|_| super::keeps_pages()) else { return };
        let shown_in = if self.offscreen.is_some() { vk::ImageLayout::TRANSFER_SRC_OPTIMAL } else { vk::ImageLayout::PRESENT_SRC_KHR };
        let range = vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(1).layer_count(1);
        let layers = vk::ImageSubresourceLayers::default().aspect_mask(vk::ImageAspectFlags::COLOR).layer_count(1);
        let turn = |image: vk::Image, from: vk::ImageLayout, to: vk::ImageLayout| {
            vk::ImageMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
                .dst_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(image)
                .subresource_range(range)
                .old_layout(from)
                .new_layout(to)
        };
        let copy = vk::ImageCopy::default().src_subresource(layers).dst_subresource(layers).extent(vk::Extent3D { width: self.extent.width, height: self.extent.height, depth: 1 });
        let (source, target) = (vk::ImageLayout::TRANSFER_SRC_OPTIMAL, vk::ImageLayout::TRANSFER_DST_OPTIMAL);
        let all = vk::PipelineStageFlags::ALL_COMMANDS;
        // SAFETY: recording, outside a render pass; the window's picture was
        // drawn right before, nothing in flight reads the kept one but
        // earlier frames, which the barrier waits for
        unsafe {
            let before = [turn(image, shown_in, source), turn(kept.image, vk::ImageLayout::UNDEFINED, target)];
            self.device.cmd_pipeline_barrier(command_buffer, all, vk::PipelineStageFlags::TRANSFER, vk::DependencyFlags::empty(), &[], &[], &before);
            self.device.cmd_copy_image(command_buffer, image, source, kept.image, target, &[copy]);
            let after = [turn(image, source, shown_in), turn(kept.image, target, vk::ImageLayout::GENERAL)];
            self.device.cmd_pipeline_barrier(command_buffer, vk::PipelineStageFlags::TRANSFER, all, vk::DependencyFlags::empty(), &[], &[], &after);
        }
        kept.filled.set(true);
    }

    /// [MIKADO] HUD: the picture drawn last with no window, straight RGBA and
    /// its size.
    pub fn picture(&self) -> Result<(Vec<u8>, u32, u32), PresentError> {
        let offscreen = self.offscreen.as_ref().ok_or_else(|| fail("the presenter has a window"))?;
        let vk::Extent2D { width, height } = self.extent;
        // SAFETY: the picture was drawn on this queue before, its pass left
        // it ready to copy from, and the copy is waited on before it is read
        let bytes = unsafe {
            let info = vk::CommandBufferAllocateInfo::default().command_pool(self.command_pool).level(vk::CommandBufferLevel::PRIMARY).command_buffer_count(1);
            let commands = self.device.allocate_command_buffers(&info).map_err(vk_fail("allocating a command buffer"))?;
            let begin = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            self.device.begin_command_buffer(commands[0], &begin).map_err(vk_fail("beginning a command buffer"))?;
            let barrier = vk::MemoryBarrier::default().src_access_mask(vk::AccessFlags::MEMORY_WRITE).dst_access_mask(vk::AccessFlags::TRANSFER_READ);
            self.device.cmd_pipeline_barrier(
                commands[0],
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[barrier],
                &[],
                &[],
            );
            let copy = vk::BufferImageCopy::default()
                .image_subresource(vk::ImageSubresourceLayers::default().aspect_mask(vk::ImageAspectFlags::COLOR).layer_count(1))
                .image_extent(vk::Extent3D { width, height, depth: 1 });
            self.device.cmd_copy_image_to_buffer(commands[0], offscreen.image, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, offscreen.buffer, &[copy]);
            self.device.end_command_buffer(commands[0]).map_err(vk_fail("ending a command buffer"))?;
            self.device.queue_submit(self.queue, &[vk::SubmitInfo::default().command_buffers(&commands)], vk::Fence::null()).map_err(vk_fail("submitting"))?;
            self.device.queue_wait_idle(self.queue).map_err(vk_fail("waiting for the picture"))?;
            self.device.free_command_buffers(self.command_pool, &commands);
            std::slice::from_raw_parts(offscreen.mapping, (width * height * 4) as usize).to_vec()
        };
        let pixels = bytes.as_chunks::<4>().0.iter().flat_map(|&[b, g, r, _]| [r, g, b, 255]).collect();
        Ok((pixels, width, height))
    }

    fn build_swapchain(&mut self) -> Result<(), PresentError> {
        if self.surface == vk::SurfaceKHR::null() {
            return self.build_offscreen();
        }
        let capabilities = unsafe {
            self.surface_instance
                .get_physical_device_surface_capabilities(self.physical_device, self.surface)
        }
        .map_err(vk_fail("querying surface capabilities"))?;

        // a current extent of u32::MAX means the surface takes its size from
        // the swapchain rather than the other way round.
        let extent = if capabilities.current_extent.width == u32::MAX {
            vk::Extent2D {
                width: self.window.0.clamp(
                    capabilities.min_image_extent.width,
                    capabilities.max_image_extent.width,
                ),
                height: self.window.1.clamp(
                    capabilities.min_image_extent.height,
                    capabilities.max_image_extent.height,
                ),
            }
        } else {
            capabilities.current_extent
        };

        if extent.width == 0 || extent.height == 0 {
            // the window is minimized, nothing to build.
            self.extent = extent;
            return Ok(());
        }

        let mut image_count = capabilities.min_image_count + 1;
        if capabilities.max_image_count > 0 && image_count > capabilities.max_image_count {
            image_count = capabilities.max_image_count;
        }

        let present_modes = unsafe {
            self.surface_instance
                .get_physical_device_surface_present_modes(self.physical_device, self.surface)
        }
        .map_err(vk_fail("querying present modes"))?;
        // mailbox where there is one, the frontend keeps the frames to the
        // console's rate itself, and a present that waits for the display,
        // as FIFO does on Mesa under Wayland, holds the next frame back with
        // it. FIFO is always there otherwise. ZAKURO_PRESENT_MODE=fifo,
        // mailbox or immediate picks one
        // [MIKADO] T021: V-Sync on is FIFO, which never tears; off is
        // mailbox, else immediate, which shows a frame as soon as it's done
        let wanted = match std::env::var("ZAKURO_PRESENT_MODE").as_deref() {
            Ok("fifo") => vec![vk::PresentModeKHR::FIFO],
            Ok("immediate") => vec![vk::PresentModeKHR::IMMEDIATE],
            Ok("mailbox") => vec![vk::PresentModeKHR::MAILBOX],
            _ if self.vsync => vec![vk::PresentModeKHR::FIFO],
            _ => vec![vk::PresentModeKHR::MAILBOX, vk::PresentModeKHR::IMMEDIATE, vk::PresentModeKHR::FIFO],
        };
        let present_mode = wanted.into_iter().find(|mode| present_modes.contains(mode)).unwrap_or(vk::PresentModeKHR::FIFO);
        self.waits = present_mode == vk::PresentModeKHR::FIFO;
        if self.swapchain == vk::SwapchainKHR::null() {
            let name = |mode: vk::PresentModeKHR| match mode {
                vk::PresentModeKHR::FIFO => "fifo".to_owned(),
                vk::PresentModeKHR::MAILBOX => "mailbox".to_owned(),
                vk::PresentModeKHR::IMMEDIATE => "immediate".to_owned(),
                vk::PresentModeKHR::FIFO_RELAXED => "fifo relaxed".to_owned(),
                other => format!("mode {}", other.as_raw()),
            };
            let all: Vec<String> = present_modes.iter().copied().map(name).collect();
            log::info!("presenting in {} mode, of {}", name(present_mode), all.join(", "));
        }

        let old = self.swapchain;
        // [MIKADO] HUD: its pictures are copied for a page to hold, where
        // the window allows it
        let copied = capabilities.supported_usage_flags.contains(vk::ImageUsageFlags::TRANSFER_SRC);
        let usage = if copied { vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC } else { vk::ImageUsageFlags::COLOR_ATTACHMENT };
        let info = vk::SwapchainCreateInfoKHR::default()
            .surface(self.surface)
            .min_image_count(image_count)
            .image_format(self.surface_format.format)
            .image_color_space(self.surface_format.color_space)
            .image_extent(extent)
            .image_array_layers(1)
            .image_usage(usage)
            .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
            .pre_transform(capabilities.current_transform)
            .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
            .present_mode(present_mode)
            .clipped(true)
            .old_swapchain(old);

        let swapchain = unsafe { self.swapchain_device.create_swapchain(&info, None) }
            .map_err(vk_fail("creating the swapchain"))?;

        self.destroy_swapchain_resources();
        if old != vk::SwapchainKHR::null() {
            unsafe { self.swapchain_device.destroy_swapchain(old, None) };
        }

        self.swapchain = swapchain;
        self.extent = extent;

        let images = unsafe { self.swapchain_device.get_swapchain_images(swapchain) }
            .map_err(vk_fail("getting swapchain images"))?;

        for image in images {
            let view = unsafe {
                self.device.create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(self.surface_format.format)
                        .subresource_range(
                            vk::ImageSubresourceRange::default()
                                .aspect_mask(vk::ImageAspectFlags::COLOR)
                                .level_count(1)
                                .layer_count(1),
                        ),
                    None,
                )
            }
            .map_err(vk_fail("creating a swapchain image view"))?;

            let attachments = [view];
            let framebuffer = unsafe {
                self.device.create_framebuffer(
                    &vk::FramebufferCreateInfo::default()
                        .render_pass(self.render_pass)
                        .attachments(&attachments)
                        .width(extent.width)
                        .height(extent.height)
                        .layers(1),
                    None,
                )
            }
            .map_err(vk_fail("creating a framebuffer"))?;

            self.images.push(image);
            self.image_views.push(view);
            self.framebuffers.push(framebuffer);
        }
        if copied {
            self.build_kept()?;
        }

        self.stale = false;
        Ok(())
    }

    fn destroy_swapchain_resources(&mut self) {
        unsafe {
            for framebuffer in self.framebuffers.drain(..) {
                self.device.destroy_framebuffer(framebuffer, None);
            }
            for view in self.image_views.drain(..) {
                self.device.destroy_image_view(view, None);
            }
            self.images.clear();
            for kept in self.kept.drain(..) {
                self.device.destroy_image_view(kept.view, None);
                self.device.destroy_image(kept.image, None);
                self.device.free_memory(kept.memory, None);
            }
            if let Some(offscreen) = self.offscreen.take() {
                self.device.destroy_image(offscreen.image, None);
                self.device.free_memory(offscreen.memory, None);
                self.device.destroy_buffer(offscreen.buffer, None);
                self.device.free_memory(offscreen.buffer_memory, None);
            }
        }
    }

    /// copies pixels into a screen's staging buffer, reallocating the image if
    /// the size changed.
    fn upload(&mut self, index: usize, image: &ScreenImage<'_>) -> Result<(), PresentError> {
        if self.screens[index].width != image.width || self.screens[index].height != image.height
        {
            unsafe { self.device.device_wait_idle() }.map_err(vk_fail("waiting for idle"))?;
            let old = std::mem::replace(
                &mut self.screens[index],
                Screen::new(
                    &self.device,
                    &self.memory_properties,
                    self.descriptor_pool,
                    self.descriptor_layout,
                    self.sampler,
                    image.width,
                    image.height,
                )?,
            );
            old.destroy(&self.device, self.descriptor_pool);
        }

        let screen = &mut self.screens[index];
        let bytes = (image.width * image.height * 4) as usize;
        let count = bytes.min(image.pixels.len());
        // SAFETY: the staging buffer is host visible, persistently mapped and
        // at least bytes long, and no command using it is in flight because
        // the frame's fence was waited on first.
        unsafe {
            std::ptr::copy_nonoverlapping(image.pixels.as_ptr(), screen.staging_mapping, count);
        }
        screen.dirty = true;
        screen.showing = true;
        Ok(())
    }

    /// the device, for the renderer to draw on, when it can share it.
    pub fn shared_device(&self) -> Option<Arc<SharedDevice>> {
        self.shared.clone()
    }

    /// [MIKADO] T021: turns V-Sync on or off, from the next frame.
    pub fn set_vsync(&mut self, on: bool) {
        if self.vsync != on {
            self.vsync = on;
            self.stale = true;
        }
    }

    /// whether a present waits for the display, rather than handing the
    /// frame over and going on.
    pub fn waits_for_display(&self) -> bool {
        self.waits
    }

    /// what a screen is drawn from this frame, pixels uploaded to its own
    /// image or an image of the renderer's the frame's set points at.
    fn source(&mut self, index: usize, image: &ScreenImage<'_>) -> Result<Source, PresentError> {
        if let Some(gpu) = image.gpu {
            self.screens[index].showing = false;
            let info = [vk::DescriptorImageInfo::default()
                .sampler(self.sampler)
                .image_view(gpu.view)
                .image_layout(vk::ImageLayout::GENERAL)];
            let write = vk::WriteDescriptorSet::default()
                .dst_set(self.gpu_sets[self.frame][index])
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .image_info(&info);
            // SAFETY: the frame's fence was waited on, so no command using
            // the set is in flight
            unsafe { self.device.update_descriptor_sets(&[write], &[]) };
            return Ok(Source::Gpu(gpu));
        }
        if !image.is_empty() {
            self.upload(index, image)?;
            return Ok(Source::Own);
        }
        let screen = &self.screens[index];
        Ok(if screen.initialized && screen.showing { Source::Own } else { Source::Nothing })
    }

    /// points the frame's 3D set at the top screen's two pictures, wherever
    /// each is drawn from.
    fn write_stereo_set(&self, sources: &[Source; 3]) {
        let view = |index: usize| match sources[index] {
            Source::Gpu(gpu) => Some((gpu.view, vk::ImageLayout::GENERAL)),
            Source::Own => Some((self.screens[index].view, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)),
            Source::Nothing => None,
        };
        let (Some(left), Some(right)) = (view(0), view(2)) else { return };
        let infos = [left, right]
            .map(|(view, layout)| [vk::DescriptorImageInfo::default().sampler(self.sampler).image_view(view).image_layout(layout)]);
        let writes = [0, 1].map(|binding| {
            vk::WriteDescriptorSet::default()
                .dst_set(self.stereo_sets[self.frame])
                .dst_binding(binding as u32)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .image_info(&infos[binding])
        });
        // SAFETY: the frame's fence was waited on, so no command using the
        // set is in flight
        unsafe { self.device.update_descriptor_sets(&writes, &[]) };
    }

    /// keeps the overlay's changes for the next frame drawn.
    fn defer(&mut self, overlay: &Overlay) {
        if let Some(painter) = &mut self.overlay {
            painter.defer(overlay);
        }
    }

    fn record(
        &self,
        command_buffer: vk::CommandBuffer,
        (image, framebuffer): (vk::Image, vk::Framebuffer),
        painter: &mut OverlayPainter,
        overlay: &Overlay,
        sources: [Source; 3],
        right: bool,
    ) -> Result<(), PresentError> {
        let device = &self.device;
        unsafe {
            device
                .begin_command_buffer(
                    command_buffer,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )
                .expect("begin command buffer");
        }
        painter.upload(device, &self.memory_properties, command_buffer, self.frame, overlay)?;
        unsafe {

            for screen in &self.screens {
                if !screen.dirty {
                    continue;
                }
                let old_layout = if screen.initialized {
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
                } else {
                    vk::ImageLayout::UNDEFINED
                };
                transition(
                    device,
                    command_buffer,
                    screen.image,
                    old_layout,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                );

                device.cmd_copy_buffer_to_image(
                    command_buffer,
                    screen.staging,
                    screen.image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[vk::BufferImageCopy::default()
                        .image_subresource(
                            vk::ImageSubresourceLayers::default()
                                .aspect_mask(vk::ImageAspectFlags::COLOR)
                                .layer_count(1),
                        )
                        .image_extent(vk::Extent3D {
                            width: screen.width,
                            height: screen.height,
                            depth: 1,
                        })],
                );

                transition(
                    device,
                    command_buffer,
                    screen.image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                );
            }

            // the renderer's work came first on the queue, its images are
            // read once what it wrote is there
            if sources.iter().any(|source| matches!(source, Source::Gpu(_))) || super::float_screen().is_some() || super::part_screens().is_some() {
                let barrier = vk::MemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
                    .dst_access_mask(vk::AccessFlags::SHADER_READ);
                device.cmd_pipeline_barrier(
                    command_buffer,
                    vk::PipelineStageFlags::ALL_COMMANDS,
                    vk::PipelineStageFlags::FRAGMENT_SHADER,
                    vk::DependencyFlags::empty(),
                    &[barrier],
                    &[],
                    &[],
                );
            }

            let clear = [vk::ClearValue {
                color: vk::ClearColorValue {
                    float32: [0.0, 0.0, 0.0, 1.0],
                },
            }];
            device.cmd_begin_render_pass(
                command_buffer,
                &vk::RenderPassBeginInfo::default()
                    .render_pass(self.render_pass)
                    .framebuffer(framebuffer)
                    .render_area(vk::Rect2D {
                        offset: vk::Offset2D { x: 0, y: 0 },
                        extent: self.extent,
                    })
                    .clear_values(&clear),
                vk::SubpassContents::INLINE,
            );
            // each screen's set and place in its image
            let whole = |index: usize| match sources[index] {
                Source::Nothing => None,
                Source::Own => Some((self.screens[index].descriptor, WHOLE)),
                Source::Gpu(gpu) => {
                    let [x, y, width, height] = gpu.area;
                    let [left, top, right, bottom] = gpu.bounds;
                    Some((self.gpu_sets[self.frame][index], [x, y, width, height, left, top, right, bottom]))
                }
            };
            // [MIKADO] HUD: the bottom screen only where the layout shows a
            // part of it, the minimap, its bounds kept half a texel in
            let minimap = super::bottom_crop(self.arrangement);
            let crop_part = |index: usize, hud_part: [f32; 4]| {
                let (set, area) = whole(index)?;
                if index != 1 || hud_part == [0.0, 0.0, 1.0, 1.0] {
                    return Some((set, area));
                }
                let [x, y, width, height, left, top, ..] = area;
                let (inset_x, inset_y) = (left - x, top - y);
                let [u, v, part_width, part_height] = hud_part;
                let (x, y, width, height) = (x + width * u, y + height * v, width * part_width, height * part_height);
                Some((set, [x, y, width, height, x + inset_x, y + inset_y, x + width - inset_x, y + height - inset_y]))
            };
            let places = place(self.extent.width, self.extent.height, self.arrangement, self.orientation, self.top_width, self.integer, self.stereo, right);
            // [MIKADO] HUD: the picture floating pieces come from, pointed at
            // by this frame's set
            let float = super::float_screen();
            // what is drawn over the split, or the same picture again, unused
            let over = float.and(super::float_over());
            let set = |index: usize| self.float_sets[self.frame * FLOAT_SETS + index];
            let point = |index: usize, first: vk::ImageView, second: vk::ImageView| {
                let image = [vk::DescriptorImageInfo::default().image_view(first).image_layout(vk::ImageLayout::GENERAL)];
                let over_image = [vk::DescriptorImageInfo::default().image_view(second).image_layout(vk::ImageLayout::GENERAL)];
                let sampler = [vk::DescriptorImageInfo::default().sampler(self.sampler)];
                let writes = [
                    vk::WriteDescriptorSet::default()
                        .dst_set(set(index))
                        .dst_binding(0)
                        .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                        .image_info(&image),
                    vk::WriteDescriptorSet::default()
                        .dst_set(set(index))
                        .dst_binding(1)
                        .descriptor_type(vk::DescriptorType::SAMPLER)
                        .image_info(&sampler),
                    vk::WriteDescriptorSet::default()
                        .dst_set(set(index))
                        .dst_binding(2)
                        .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                        .image_info(&over_image),
                ];
                device.update_descriptor_sets(&writes, &[]);
            };
            if let Some(float) = float {
                point(0, float.view, over.unwrap_or(float).view);
            }
            // [MIKADO] HUD: the top screen's scene and the parts over it, for
            // a page laid out anew
            let apart = if places.iter().any(|(_, shown)| matches!(shown, Shown::Piece(_))) { super::part_screens() } else { None };
            if let Some((_, parts)) = apart {
                point(SCENE_SET, parts.scene.view, parts.small.view);
                for (index, part) in parts.over.iter().enumerate() {
                    if let Some(part) = part {
                        point(1 + index, part.view, part.view);
                    }
                }
            }
            let crop = |index: usize| crop_part(index, minimap);
            // [MIKADO] HUD: the page before this one, alone while it is held
            let held = self.held_page();
            let alone = held.as_ref().is_some_and(|&(left, _)| left >= 1.0);
            for (viewport, shown) in places.into_iter().filter(|_| !alone) {
                // [MIKADO] HUD: the scene by itself where the top screen goes
                if let (Shown::Top, Some((scene, parts))) = (shown, apart) {
                    let closer = if scene.painted == 0 { 1.0 + parts.lens * crate::hud::parts::CLOSER } else { 1.0 };
                    let constants: Vec<u8> = [scene.bright, scene.blur, scene.shade[0], scene.shade[1] / 400.0, closer, parts.edge[0] / 400.0, parts.edge[1] / 240.0, 0.0].iter().chain(&parts.veils[0]).flat_map(|c| c.to_le_bytes()).collect();
                    set_viewport(device, command_buffer, viewport, self.extent);
                    device.cmd_bind_pipeline(command_buffer, vk::PipelineBindPoint::GRAPHICS, self.scene_pipeline);
                    device.cmd_bind_descriptor_sets(command_buffer, vk::PipelineBindPoint::GRAPHICS, self.scene_pipeline_layout, 0, &[set(SCENE_SET)], &[]);
                    device.cmd_push_constants(command_buffer, self.scene_pipeline_layout, vk::ShaderStageFlags::VERTEX, VERT_CONSTANTS_OFFSET, &self.orientation.clockwise_angle().to_le_bytes());
                    device.cmd_push_constants(command_buffer, self.scene_pipeline_layout, vk::ShaderStageFlags::FRAGMENT, FRAG_CONSTANTS_OFFSET, &constants);
                    device.cmd_draw(command_buffer, 3, 1, 0, 0);
                    continue;
                }
                let index = match shown {
                    Shown::Top | Shown::Both => 0,
                    Shown::Bottom | Shown::Piece(..) => 1,
                    Shown::Right => 2,
                };
                // [MIKADO] HUD: a floating piece: its part of the picture with
                // what covers it, a little room around for its shadow
                // [MIKADO] HUD: or one of the top screen, one after another
                // the parts of it the piece shows, none of them while the
                // top screen isn't taken apart
                if let Shown::Piece(placed) = shown {
                    let bottom = placed.piece.source == PieceSource::Bottom;
                    let pictures: Vec<(usize, GpuScreen)> = match (bottom, float, apart) {
                        (true, Some(float), _) => vec![(0, float)],
                        (false, _, Some((_, parts))) if placed.piece.source.shows(parts.message) => placed.piece.source.parts().filter_map(|part| Some((1 + part, parts.over[part]?))).collect(),
                        _ => Vec::new(),
                    };
                    let [across, down] = placed.piece.source.size();
                    let [u, v, w, h] = placed.part;
                    let (pad_x, pad_y) = (FLOAT_PAD * viewport.width / (w * across).max(1.0), FLOAT_PAD * viewport.height / (h * down).max(1.0));
                    let padded = Viewport { x: viewport.x - pad_x, y: viewport.y - pad_y, width: viewport.width + 2.0 * pad_x, height: viewport.height + 2.0 * pad_y };
                    let (pad_u, pad_v) = (FLOAT_PAD / across, FLOAT_PAD / down);
                    let area = [u - pad_u, v - pad_v, w + 2.0 * pad_u, h + 2.0 * pad_v];
                    // a texel, how far faded in, the shadow, the backing, how
                    // much denser half-covered pixels get
                    // and the layer it shows, and whether there is one over the split
                    // [MIKADO] HUD: a piece with a plate gets a darker shadow
                    // too, its text kept apart from the plate's edge
                    let [shadow, backing, dense] = placed.piece.look();
                    let split = bottom && over.is_some();
                    let (below, shows) = super::float_veil();
                    let fade = if bottom { placed.fade * shows } else { placed.fade };
                    let style = [1.0 / across, 1.0 / down, fade, shadow, backing, dense, placed.piece.layer as f32, split as u8 as f32];
                    let drawn = !pictures.is_empty();
                    for (index, picture) in pictures {
                        let veil = match apart {
                            Some((_, parts)) if index > 0 => parts.veils[index],
                            _ => below,
                        };
                        let [left, top, right, bottom] = picture.bounds;
                        let (half_u, half_v) = (left - picture.area[0], top - picture.area[1]);
                        let bounds = [(u + half_u).max(left), (v + half_v).max(top), (u + w - half_u).min(right), (v + h - half_v).min(bottom)];
                        // where a bar begins to fade, and where it is gone
                        let soft = placed.piece.soft / across;
                        let gone = if soft > 0.0 { u + w } else { u };
                        let ends = if soft != 0.0 { [gone - soft, gone, 1.0, 0.0] } else { [0.0; 4] };
                        let constants: Vec<u8> = area.iter().chain(&bounds).chain(&style).chain(&veil).chain(&ends).flat_map(|c| c.to_le_bytes()).collect();
                        set_viewport(device, command_buffer, padded, self.extent);
                        device.cmd_bind_pipeline(command_buffer, vk::PipelineBindPoint::GRAPHICS, self.float_pipeline);
                        device.cmd_bind_descriptor_sets(command_buffer, vk::PipelineBindPoint::GRAPHICS, self.float_pipeline_layout, 0, &[set(index)], &[]);
                        device.cmd_push_constants(command_buffer, self.float_pipeline_layout, vk::ShaderStageFlags::VERTEX, VERT_CONSTANTS_OFFSET, &self.orientation.clockwise_angle().to_le_bytes());
                        device.cmd_push_constants(command_buffer, self.float_pipeline_layout, vk::ShaderStageFlags::FRAGMENT, FRAG_CONSTANTS_OFFSET, &constants);
                        device.cmd_draw(command_buffer, 3, 1, 0, 0);
                    }
                    if drawn || !bottom {
                        continue;
                    }
                }
                // [MIKADO] HUD: a piece shows its part of the bottom screen
                let found = match shown {
                    Shown::Piece(placed) => crop_part(1, placed.part),
                    _ => crop(index),
                };
                let Some((descriptor, area)) = found else { continue };
                let mut constants: Vec<u8> = area.iter().flat_map(|c| c.to_le_bytes()).collect();
                constants.extend_from_slice(&self.filter.mode().to_le_bytes());
                let (pipeline, layout, set) = if shown == Shown::Both {
                    // then how the eyes show, and the right eye's place
                    let Some((_, right)) = crop(2) else { continue };
                    let stereo = if self.stereo.mode == StereoMode::Anaglyph { 1i32 } else { 2 };
                    for word in [stereo, self.stereo.swap as i32, 0] {
                        constants.extend_from_slice(&word.to_le_bytes());
                    }
                    constants.extend(right.iter().flat_map(|c| c.to_le_bytes()));
                    (self.stereo_pipeline, self.stereo_pipeline_layout, self.stereo_sets[self.frame])
                } else {
                    (self.pipeline, self.pipeline_layout, descriptor)
                };
                set_viewport(device, command_buffer, viewport, self.extent);
                device.cmd_bind_pipeline(command_buffer, vk::PipelineBindPoint::GRAPHICS, pipeline);
                device.cmd_bind_descriptor_sets(command_buffer, vk::PipelineBindPoint::GRAPHICS, layout, 0, &[set], &[]);
                device.cmd_push_constants(command_buffer, layout, vk::ShaderStageFlags::VERTEX, VERT_CONSTANTS_OFFSET, &self.orientation.clockwise_angle().to_le_bytes());
                device.cmd_push_constants(command_buffer, layout, vk::ShaderStageFlags::FRAGMENT, FRAG_CONSTANTS_OFFSET, &constants);
                device.cmd_draw(command_buffer, 3, 1, 0, 0);
            }

            if let Some((left, kept)) = held {
                point(KEPT_SET, kept.view, kept.view);
                let window = Viewport { x: 0.0, y: 0.0, width: self.extent.width as f32, height: self.extent.height as f32 };
                set_viewport(device, command_buffer, window, self.extent);
                device.cmd_bind_pipeline(command_buffer, vk::PipelineBindPoint::GRAPHICS, self.kept_pipeline);
                device.cmd_bind_descriptor_sets(command_buffer, vk::PipelineBindPoint::GRAPHICS, self.kept_pipeline_layout, 0, &[set(KEPT_SET)], &[]);
                device.cmd_push_constants(command_buffer, self.kept_pipeline_layout, vk::ShaderStageFlags::VERTEX, VERT_CONSTANTS_OFFSET, &0i32.to_le_bytes());
                device.cmd_push_constants(command_buffer, self.kept_pipeline_layout, vk::ShaderStageFlags::FRAGMENT, FRAG_CONSTANTS_OFFSET, &left.to_le_bytes());
                device.cmd_draw(command_buffer, 3, 1, 0, 0);
            }

            painter.draw(device, command_buffer, self.frame, overlay, self.extent);
            device.cmd_end_render_pass(command_buffer);
            if !alone {
                self.keep(command_buffer, image);
            }
            device.end_command_buffer(command_buffer).expect("end command buffer");
        }
        Ok(())
    }
}

impl Presenter for VulkanPresenter {
    fn name(&self) -> &'static str {
        "vulkan"
    }

    fn present(
        &mut self,
        top: ScreenImage<'_>,
        bottom: ScreenImage<'_>,
        right: ScreenImage<'_>,
        overlay: &Overlay,
    ) -> Result<(), PresentError> {
        if self.stale {
            // the swapchain no longer matches the window. rebuilding it is
            // what lets a minimized window come back: while minimized the
            // surface has no size, nothing is built, and stale stays set
            // until the window is restored to a size again, so the guard
            // below for an empty extent must not come first.
            self.defer(overlay);
            unsafe { self.device.device_wait_idle() }.map_err(vk_fail("waiting for idle"))?;
            self.build_swapchain()?;
            if self.extent.width == 0 || self.extent.height == 0 {
                // still minimized, keep waiting for a size.
                return Ok(());
            }
            return Err(PresentError::OutOfDate);
        }
        if self.extent.width == 0 || self.extent.height == 0 {
            self.defer(overlay);
            return Ok(());
        }

        let frame = self.frame;
        let fence = self.in_flight[frame];
        unsafe {
            self.device
                .wait_for_fences(&[fence], true, u64::MAX)
                .map_err(vk_fail("waiting for a fence"))?;
        }

        let acquired = match self.offscreen {
            // [MIKADO] HUD: with no window there is the one picture
            Some(_) => Ok((0, false)),
            None => unsafe {
                self.swapchain_device.acquire_next_image(
                    self.swapchain,
                    u64::MAX,
                    self.image_available[frame],
                    vk::Fence::null(),
                )
            },
        };
        let (image_index, suboptimal) = match acquired {
            Ok(result) => result,
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                self.stale = true;
                self.defer(overlay);
                return Err(PresentError::OutOfDate);
            }
            Err(error) => {
                self.defer(overlay);
                return Err(vk_fail("acquiring an image")(error));
            }
        };

        // only reset the fence once we know we are going to submit.
        unsafe {
            self.device
                .reset_fences(&[fence])
                .map_err(vk_fail("resetting a fence"))?;
        }

        for screen in &mut self.screens {
            screen.dirty = false;
        }
        // the right eye's picture shows only in a frame that has one
        let has_right = !right.is_empty();
        let sources = [self.source(0, &top)?, self.source(1, &bottom)?, self.source(2, &right)?];
        if has_right && matches!(self.stereo.mode, StereoMode::Anaglyph | StereoMode::Interlaced) {
            self.write_stereo_set(&sources);
        }

        let command_buffer = self.command_buffers[frame];
        unsafe {
            self.device
                .reset_command_buffer(command_buffer, vk::CommandBufferResetFlags::empty())
                .map_err(vk_fail("resetting a command buffer"))?;
        }
        // the painter is taken out while it records, it and the presenter
        // both being borrowed
        let mut painter = self.overlay.take().expect("the overlay painter lives as long as the presenter");
        painter.begin_frame(&self.device, frame);
        let recorded = self.record(command_buffer, (self.images[image_index as usize], self.framebuffers[image_index as usize]), &mut painter, overlay, sources, has_right);
        painter.free(frame, overlay);
        self.overlay = Some(painter);
        recorded?;

        for screen in &mut self.screens {
            if screen.dirty {
                screen.initialized = true;
            }
        }

        let wait = [self.image_available[frame]];
        let signal = [self.render_finished[frame]];
        let stages = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
        let buffers = [command_buffer];
        // [MIKADO] HUD: with no window nothing is waited on nor shown
        if self.offscreen.is_some() {
            let submit = vk::SubmitInfo::default().command_buffers(&buffers);
            unsafe { self.device.queue_submit(self.queue, &[submit], fence) }.map_err(vk_fail("submitting"))?;
            self.frame = (self.frame + 1) % FRAMES_IN_FLIGHT;
            return Ok(());
        }
        let submit = vk::SubmitInfo::default()
            .wait_semaphores(&wait)
            .wait_dst_stage_mask(&stages)
            .command_buffers(&buffers)
            .signal_semaphores(&signal);
        unsafe {
            self.device
                .queue_submit(self.queue, &[submit], fence)
                .map_err(vk_fail("submitting"))?;
        }

        let swapchains = [self.swapchain];
        let indices = [image_index];
        let present = vk::PresentInfoKHR::default()
            .wait_semaphores(&signal)
            .swapchains(&swapchains)
            .image_indices(&indices);
        let result = unsafe { self.swapchain_device.queue_present(self.queue, &present) };

        self.frame = (self.frame + 1) % FRAMES_IN_FLIGHT;

        match result {
            Ok(false) if !suboptimal => Ok(()),
            Ok(_) => {
                self.stale = true;
                Ok(())
            }
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                self.stale = true;
                Err(PresentError::OutOfDate)
            }
            Err(error) => Err(vk_fail("presenting")(error)),
        }
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.window = (width.max(1), height.max(1));
        self.stale = true;
    }

    fn set_layout(&mut self, arrangement: ScreenLayout) {
        self.arrangement = arrangement;
    }

    fn set_orientation(&mut self, orientation: ScreenOrientation) {
        self.orientation = orientation;
    }

    fn set_top_width(&mut self, width: f32) {
        self.top_width = width;
    }

    fn set_scaling(&mut self, filter: ScreenFilter, integer: bool) {
        self.filter = filter;
        self.integer = integer;
    }

    fn set_stereo(&mut self, stereo: Stereo) {
        self.stereo = stereo;
    }
}

impl Drop for VulkanPresenter {
    fn drop(&mut self) {
        unsafe {
            let _ = self.device.device_wait_idle();
            for screen in std::mem::replace(&mut self.screens, [Screen::null(), Screen::null(), Screen::null()]) {
                screen.destroy(&self.device, self.descriptor_pool);
            }
            self.destroy_swapchain_resources();
            if self.swapchain != vk::SwapchainKHR::null() {
                self.swapchain_device.destroy_swapchain(self.swapchain, None);
            }
            for semaphore in self.image_available.drain(..) {
                self.device.destroy_semaphore(semaphore, None);
            }
            for semaphore in self.render_finished.drain(..) {
                self.device.destroy_semaphore(semaphore, None);
            }
            for fence in self.in_flight.drain(..) {
                self.device.destroy_fence(fence, None);
            }
            if let Some(mut painter) = self.overlay.take() {
                painter.destroy(&self.device);
            }
            self.device.destroy_command_pool(self.command_pool, None);
            self.device.destroy_sampler(self.sampler, None);
            self.device.destroy_pipeline(self.pipeline, None);
            self.device.destroy_pipeline_layout(self.pipeline_layout, None);
            self.device.destroy_pipeline(self.kept_pipeline, None);
            self.device.destroy_pipeline_layout(self.kept_pipeline_layout, None);
            self.device.destroy_pipeline(self.scene_pipeline, None);
            self.device.destroy_pipeline_layout(self.scene_pipeline_layout, None);
            self.device.destroy_pipeline(self.float_pipeline, None);
            self.device.destroy_pipeline_layout(self.float_pipeline_layout, None);
            self.device.destroy_descriptor_pool(self.float_pool, None);
            self.device.destroy_descriptor_set_layout(self.float_layout, None);
            self.device.destroy_pipeline(self.stereo_pipeline, None);
            self.device.destroy_pipeline_layout(self.stereo_pipeline_layout, None);
            self.device.destroy_descriptor_set_layout(self.stereo_layout, None);
            self.device
                .destroy_descriptor_pool(self.descriptor_pool, None);
            self.device
                .destroy_descriptor_set_layout(self.descriptor_layout, None);
            self.device.destroy_render_pass(self.render_pass, None);
            // a shared device and its instance go with the last of the
            // renderer and this, the surface before
            if self.shared.is_none() {
                self.device.destroy_device(None);
            }
            if self.surface != vk::SurfaceKHR::null() {
                self.surface_instance.destroy_surface(self.surface, None);
            }
            if self.shared.is_none() {
                self.instance.destroy_instance(None);
            }
        }
        let _ = self.queue_family;
    }
}

// ---------------------------------------------------------------------------
// Setup helpers
// ---------------------------------------------------------------------------

/// what a presenter is made on: the instance, the window's surface or none,
/// and the device, which the renderer may share.
struct Opened {
    entry: ash::Entry,
    instance: ash::Instance,
    surface_instance: ash::khr::surface::Instance,
    surface: vk::SurfaceKHR,
    physical_device: vk::PhysicalDevice,
    queue_family: u32,
    memory_properties: vk::PhysicalDeviceMemoryProperties,
    shared: ManuallyDrop<Option<Arc<SharedDevice>>>,
    device: ash::Device,
    queue: vk::Queue,
    surface_format: vk::SurfaceFormatKHR,
}

fn pick_device(
    instance: &ash::Instance,
    surface_instance: &ash::khr::surface::Instance,
    surface: vk::SurfaceKHR,
) -> Result<(vk::PhysicalDevice, u32), PresentError> {
    let devices = unsafe { instance.enumerate_physical_devices() }
        .map_err(vk_fail("enumerating devices"))?;

    let mut best: Option<(vk::PhysicalDevice, u32, u32)> = None;
    for device in devices {
        let families = unsafe { instance.get_physical_device_queue_family_properties(device) };
        for (index, family) in families.iter().enumerate() {
            if !family.queue_flags.contains(vk::QueueFlags::GRAPHICS) {
                continue;
            }
            let supported = unsafe {
                surface_instance.get_physical_device_surface_support(
                    device,
                    index as u32,
                    surface,
                )
            }
            .unwrap_or(false);
            if !supported {
                continue;
            }
            // prefer a discrete GPU, then integrated, then anything.
            let properties = unsafe { instance.get_physical_device_properties(device) };
            let score = match properties.device_type {
                vk::PhysicalDeviceType::DISCRETE_GPU => 3,
                vk::PhysicalDeviceType::INTEGRATED_GPU => 2,
                _ => 1,
            };
            if best.is_none_or(|(_, _, current)| score > current) {
                best = Some((device, index as u32, score));
            }
            break;
        }
    }

    best.map(|(device, family, _)| (device, family))
        .ok_or_else(|| fail("no Vulkan device can present to this window"))
}

fn choose_format(
    surface_instance: &ash::khr::surface::Instance,
    physical_device: vk::PhysicalDevice,
    surface: vk::SurfaceKHR,
) -> Result<vk::SurfaceFormatKHR, PresentError> {
    let formats = unsafe {
        surface_instance.get_physical_device_surface_formats(physical_device, surface)
    }
    .map_err(vk_fail("querying surface formats"))?;

    // the emulator produces straight sRGB-ish bytes, so an UNORM target keeps
    // them looking the way the console does.
    formats
        .iter()
        .copied()
        .find(|f| {
            f.format == vk::Format::B8G8R8A8_UNORM
                && f.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR
        })
        .or_else(|| formats.first().copied())
        .ok_or_else(|| fail("the surface reports no formats"))
}

fn create_render_pass(
    device: &ash::Device,
    format: vk::Format,
    shown_in: vk::ImageLayout,
) -> Result<vk::RenderPass, PresentError> {
    let attachments = [vk::AttachmentDescription::default()
        .format(format)
        .samples(vk::SampleCountFlags::TYPE_1)
        .load_op(vk::AttachmentLoadOp::CLEAR)
        .store_op(vk::AttachmentStoreOp::STORE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .final_layout(shown_in)];

    let color = [vk::AttachmentReference::default()
        .attachment(0)
        .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
    let subpasses = [vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(&color)];

    let dependencies = [vk::SubpassDependency::default()
        .src_subpass(vk::SUBPASS_EXTERNAL)
        .dst_subpass(0)
        .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
        .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
        .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)];

    unsafe {
        device.create_render_pass(
            &vk::RenderPassCreateInfo::default()
                .attachments(&attachments)
                .subpasses(&subpasses)
                .dependencies(&dependencies),
            None,
        )
    }
    .map_err(vk_fail("creating the render pass"))
}

/// a set of pictures the fragment shader samples, one or the top screen's
/// two for 3D.
fn create_descriptor_layout(
    device: &ash::Device,
    pictures: u32,
) -> Result<vk::DescriptorSetLayout, PresentError> {
    let bindings: Vec<vk::DescriptorSetLayoutBinding> = (0..pictures)
        .map(|binding| {
            vk::DescriptorSetLayoutBinding::default()
                .binding(binding)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT)
        })
        .collect();
    unsafe {
        device.create_descriptor_set_layout(
            &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
            None,
        )
    }
    .map_err(vk_fail("creating the descriptor set layout"))
}

fn create_pipeline(
    device: &ash::Device,
    render_pass: vk::RenderPass,
    descriptor_layout: vk::DescriptorSetLayout,
    fragment_spirv: &[u8],
    constants_size: u32,
) -> Result<(vk::PipelineLayout, vk::Pipeline), PresentError> {
    create_pipeline_blended(device, render_pass, descriptor_layout, fragment_spirv, constants_size, false)
}

/// the same, [MIKADO] HUD: blended over what is drawn already, for colours
/// that come multiplied by their alpha, when blended is set.
fn create_pipeline_blended(
    device: &ash::Device,
    render_pass: vk::RenderPass,
    descriptor_layout: vk::DescriptorSetLayout,
    fragment_spirv: &[u8],
    constants_size: u32,
    blended: bool,
) -> Result<(vk::PipelineLayout, vk::Pipeline), PresentError> {
    let vertex = create_shader_module(device, VERTEX_SPIRV)?;
    let fragment = create_shader_module(device, fragment_spirv)?;

    let layouts = [descriptor_layout];
    let constants = [
        vk::PushConstantRange::default()
        .stage_flags(vk::ShaderStageFlags::VERTEX)
        .offset(VERT_CONSTANTS_OFFSET)
        .size(4),
        vk::PushConstantRange::default()
        .stage_flags(vk::ShaderStageFlags::FRAGMENT)
        .offset(FRAG_CONSTANTS_OFFSET)
        .size(constants_size)];
    let pipeline_layout = unsafe {
        device.create_pipeline_layout(
            &vk::PipelineLayoutCreateInfo::default()
                .set_layouts(&layouts)
                .push_constant_ranges(&constants),
            None,
        )
    }
    .map_err(vk_fail("creating the pipeline layout"))?;

    let stages = [
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::VERTEX)
            .module(vertex)
            .name(c"main"),
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::FRAGMENT)
            .module(fragment)
            .name(c"main"),
    ];

    // the vertex shader builds its own triangle, so there is no input state.
    let vertex_input = vk::PipelineVertexInputStateCreateInfo::default();
    let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
        .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let viewport_state = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let rasterization = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(vk::CullModeFlags::NONE)
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .line_width(1.0);
    let multisample = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(vk::SampleCountFlags::TYPE_1);
    let blend_attachments = [vk::PipelineColorBlendAttachmentState::default()
        .color_write_mask(vk::ColorComponentFlags::RGBA)
        .blend_enable(blended)
        .src_color_blend_factor(vk::BlendFactor::ONE)
        .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
        .color_blend_op(vk::BlendOp::ADD)
        .src_alpha_blend_factor(vk::BlendFactor::ONE)
        .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
        .alpha_blend_op(vk::BlendOp::ADD)];
    let blend =
        vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend_attachments);
    let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic =
        vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

    let info = vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(&vertex_input)
        .input_assembly_state(&assembly)
        .viewport_state(&viewport_state)
        .rasterization_state(&rasterization)
        .multisample_state(&multisample)
        .color_blend_state(&blend)
        .dynamic_state(&dynamic)
        .layout(pipeline_layout)
        .render_pass(render_pass)
        .subpass(0);

    let pipelines = unsafe {
        device.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None)
    }
    .map_err(|(_, error)| vk_fail("creating the pipeline")(error))?;

    unsafe {
        device.destroy_shader_module(vertex, None);
        device.destroy_shader_module(fragment, None);
    }

    Ok((pipeline_layout, pipelines[0]))
}

pub(super) fn create_shader_module(
    device: &ash::Device,
    spirv: &[u8],
) -> Result<vk::ShaderModule, PresentError> {
    if !spirv.len().is_multiple_of(4) {
        return Err(fail("SPIR-V is not a whole number of words"));
    }
    let words: Vec<u32> = spirv
        .as_chunks::<4>().0.iter()
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    unsafe {
        device.create_shader_module(
            &vk::ShaderModuleCreateInfo::default().code(&words),
            None,
        )
    }
    .map_err(vk_fail("creating a shader module"))
}

pub(super) fn find_memory_type(
    properties: &vk::PhysicalDeviceMemoryProperties,
    type_bits: u32,
    wanted: vk::MemoryPropertyFlags,
) -> Option<u32> {
    (0..properties.memory_type_count).find(|&i| {
        type_bits & (1 << i) != 0
            && properties.memory_types[i as usize]
                .property_flags
                .contains(wanted)
    })
}

pub(super) fn transition(
    device: &ash::Device,
    command_buffer: vk::CommandBuffer,
    image: vk::Image,
    from: vk::ImageLayout,
    to: vk::ImageLayout,
) {
    let (src_access, dst_access, src_stage, dst_stage) = match (from, to) {
        (vk::ImageLayout::UNDEFINED, vk::ImageLayout::TRANSFER_DST_OPTIMAL) => (
            vk::AccessFlags::empty(),
            vk::AccessFlags::TRANSFER_WRITE,
            vk::PipelineStageFlags::TOP_OF_PIPE,
            vk::PipelineStageFlags::TRANSFER,
        ),
        (vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL, vk::ImageLayout::TRANSFER_DST_OPTIMAL) => (
            vk::AccessFlags::SHADER_READ,
            vk::AccessFlags::TRANSFER_WRITE,
            vk::PipelineStageFlags::FRAGMENT_SHADER,
            vk::PipelineStageFlags::TRANSFER,
        ),
        _ => (
            vk::AccessFlags::TRANSFER_WRITE,
            vk::AccessFlags::SHADER_READ,
            vk::PipelineStageFlags::TRANSFER,
            vk::PipelineStageFlags::FRAGMENT_SHADER,
        ),
    };

    let barrier = vk::ImageMemoryBarrier::default()
        .old_layout(from)
        .new_layout(to)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .image(image)
        .subresource_range(
            vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .level_count(1)
                .layer_count(1),
        )
        .src_access_mask(src_access)
        .dst_access_mask(dst_access);

    unsafe {
        device.cmd_pipeline_barrier(
            command_buffer,
            src_stage,
            dst_stage,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &[barrier],
        );
    }
}

fn set_viewport(
    device: &ash::Device,
    command_buffer: vk::CommandBuffer,
    viewport: Viewport,
    extent: vk::Extent2D,
) {
    unsafe {
        device.cmd_set_viewport(
            command_buffer,
            0,
            &[vk::Viewport {
                x: viewport.x,
                y: viewport.y,
                width: viewport.width,
                height: viewport.height,
                min_depth: 0.0,
                max_depth: 1.0,
            }],
        );
        // the scissor has to be clamped to the framebuffer or validation
        // complains when the window is smaller than the layout wants.
        let x = viewport.x.max(0.0) as i32;
        let y = viewport.y.max(0.0) as i32;
        let width = (viewport.width as u32).min(extent.width.saturating_sub(x as u32));
        let height = (viewport.height as u32).min(extent.height.saturating_sub(y as u32));
        device.cmd_set_scissor(
            command_buffer,
            0,
            &[vk::Rect2D {
                offset: vk::Offset2D { x, y },
                extent: vk::Extent2D { width, height },
            }],
        );
    }
}

impl Screen {
    fn null() -> Screen {
        Screen {
            width: 0,
            height: 0,
            image: vk::Image::null(),
            memory: vk::DeviceMemory::null(),
            view: vk::ImageView::null(),
            staging: vk::Buffer::null(),
            staging_memory: vk::DeviceMemory::null(),
            staging_mapping: std::ptr::null_mut(),
            staging_size: 0,
            descriptor: vk::DescriptorSet::null(),
            initialized: false,
            dirty: false,
            showing: false,
        }
    }

    fn new(
        device: &ash::Device,
        memory_properties: &vk::PhysicalDeviceMemoryProperties,
        pool: vk::DescriptorPool,
        layout: vk::DescriptorSetLayout,
        sampler: vk::Sampler,
        width: u32,
        height: u32,
    ) -> Result<Screen, PresentError> {
        let size = (width as vk::DeviceSize) * (height as vk::DeviceSize) * 4;

        let image = unsafe {
            device.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(vk::Format::R8G8B8A8_UNORM)
                    .extent(vk::Extent3D {
                        width,
                        height,
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .initial_layout(vk::ImageLayout::UNDEFINED),
                None,
            )
        }
        .map_err(vk_fail("creating a screen image"))?;

        let requirements = unsafe { device.get_image_memory_requirements(image) };
        let type_index = find_memory_type(
            memory_properties,
            requirements.memory_type_bits,
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
        )
        .ok_or_else(|| fail("no device-local memory for a screen image"))?;
        let memory = unsafe {
            device.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(type_index),
                None,
            )
        }
        .map_err(vk_fail("allocating image memory"))?;
        unsafe { device.bind_image_memory(image, memory, 0) }
            .map_err(vk_fail("binding image memory"))?;

        let view = unsafe {
            device.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(vk::Format::R8G8B8A8_UNORM)
                    .subresource_range(
                        vk::ImageSubresourceRange::default()
                            .aspect_mask(vk::ImageAspectFlags::COLOR)
                            .level_count(1)
                            .layer_count(1),
                    ),
                None,
            )
        }
        .map_err(vk_fail("creating a screen image view"))?;

        let staging = unsafe {
            device.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(size)
                    .usage(vk::BufferUsageFlags::TRANSFER_SRC)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )
        }
        .map_err(vk_fail("creating a staging buffer"))?;

        let staging_requirements = unsafe { device.get_buffer_memory_requirements(staging) };
        let staging_type = find_memory_type(
            memory_properties,
            staging_requirements.memory_type_bits,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        )
        .ok_or_else(|| fail("no host-visible memory for a staging buffer"))?;
        let staging_memory = unsafe {
            device.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(staging_requirements.size)
                    .memory_type_index(staging_type),
                None,
            )
        }
        .map_err(vk_fail("allocating staging memory"))?;
        unsafe { device.bind_buffer_memory(staging, staging_memory, 0) }
            .map_err(vk_fail("binding staging memory"))?;

        // mapped once and kept mapped, the buffer is written every frame.
        let staging_mapping = unsafe {
            device.map_memory(
                staging_memory,
                0,
                staging_requirements.size,
                vk::MemoryMapFlags::empty(),
            )
        }
        .map_err(vk_fail("mapping staging memory"))? as *mut u8;

        let layouts = [layout];
        let descriptors = unsafe {
            device.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(pool)
                    .set_layouts(&layouts),
            )
        }
        .map_err(vk_fail("allocating a descriptor set"))?;
        let descriptor = descriptors[0];

        let image_info = [vk::DescriptorImageInfo::default()
            .sampler(sampler)
            .image_view(view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
        unsafe {
            device.update_descriptor_sets(
                &[vk::WriteDescriptorSet::default()
                    .dst_set(descriptor)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .image_info(&image_info)],
                &[],
            );
        }

        Ok(Screen {
            width,
            height,
            image,
            memory,
            view,
            staging,
            staging_memory,
            staging_mapping,
            staging_size: staging_requirements.size,
            descriptor,
            initialized: false,
            dirty: false,
            showing: false,
        })
    }

    fn destroy(self, device: &ash::Device, pool: vk::DescriptorPool) {
        if self.image == vk::Image::null() {
            return;
        }
        unsafe {
            let _ = device.free_descriptor_sets(pool, &[self.descriptor]);
            device.destroy_image_view(self.view, None);
            device.destroy_image(self.image, None);
            device.free_memory(self.memory, None);
            device.unmap_memory(self.staging_memory);
            device.destroy_buffer(self.staging, None);
            device.free_memory(self.staging_memory, None);
        }
        let _ = self.staging_size;
    }
}
