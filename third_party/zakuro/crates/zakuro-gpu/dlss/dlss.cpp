// [MIKADO] T120: NVIDIA DLSS Super Resolution through Streamline 2.x for Zakuro's Vulkan renderer, a C ABI the Rust
// side calls (zakuro-gpu/src/dlss.rs). Adapted from Monado's runtime/nvn/vulkan/dlss.cpp (same author, MIT).
//
// Streamline's manual hooking mode: Vulkan is called directly; before the instance and the device are made the DLSS
// plugin's extensions, features and queues are added, the device is then handed to Streamline (slSetVulkanInfo) and
// the swapchain calls it intercepts go through its proxies (mk_dlss_proxy). Loaded at run time from sl.interposer.dll
// next to the program: without the DLLs, without an RTX GPU or with DLSS off, nothing of this runs.
// Headers: third_party/streamline/include (NVIDIA, MIT). The DLLs are the player's own download, never shipped.
#include <math.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <vulkan/vulkan.h>

#include <sl.h>
#include <sl_consts.h>
#include <sl_dlss.h>
#include <sl_hooks.h>
#include <sl_helpers_vk.h>

#define DLOG(...) fprintf(stderr, __VA_ARGS__)

static HMODULE sl_mod;
static bool sl_ok, dlss_ok;
static PFun_slInit *p_slInit;
static PFun_slShutdown *p_slShutdown;
static PFun_slGetFeatureRequirements *p_slGetFeatureRequirements;
static PFun_slSetVulkanInfo *p_slSetVulkanInfo;
static PFun_slIsFeatureSupported *p_slIsFeatureSupported;
static PFun_slGetFeatureFunction *p_slGetFeatureFunction;
static PFun_slGetNewFrameToken *p_slGetNewFrameToken;
static PFun_slSetConstants *p_slSetConstants;
static PFun_slSetTagForFrame *p_slSetTagForFrame;
static PFun_slEvaluateFeature *p_slEvaluateFeature;
static PFun_slDLSSSetOptions *p_slDLSSSetOptions;
static PFun_slDLSSGetOptimalSettings *p_slDLSSGetOptimalSettings;
static PFN_vkGetDeviceProcAddr p_proxyDeviceProcAddr;
static sl::FeatureRequirements reqs;

static void sl_log(sl::LogType type, const char *msg) {
    if (type != sl::LogType::eInfo) DLOG("[dlss] %s", msg);
}

extern "C" {

struct MkImage {
    VkImage image;
    VkImageView view;
    uint32_t format;
    uint32_t width;
    uint32_t height;
};

// Before the Vulkan instance: Streamline with the DLSS plugin, from the program's folder.
bool mk_dlss_init(int verbose) {
    if (sl_ok) return true;
    wchar_t dir[MAX_PATH];
    DWORD n = GetModuleFileNameW(NULL, dir, MAX_PATH);
    while (n && dir[n - 1] != L'\\' && dir[n - 1] != L'/') n--;
    dir[n] = 0;
    wchar_t path[MAX_PATH + 32];
    swprintf(path, MAX_PATH + 32, L"%lssl.interposer.dll", dir);
    sl_mod = LoadLibraryW(path);
    if (!sl_mod) { DLOG("[dlss] sl.interposer.dll not found next to the program: DLSS unavailable\n"); return false; }
#define GET(f) p_##f = (PFun_##f *)(void *)GetProcAddress(sl_mod, #f)
    GET(slInit); GET(slShutdown); GET(slGetFeatureRequirements); GET(slSetVulkanInfo); GET(slIsFeatureSupported);
    GET(slGetFeatureFunction); GET(slGetNewFrameToken); GET(slSetConstants); GET(slSetTagForFrame); GET(slEvaluateFeature);
#undef GET
    p_proxyDeviceProcAddr = (PFN_vkGetDeviceProcAddr)(void *)GetProcAddress(sl_mod, "vkGetDeviceProcAddr");
    if (!p_slInit || !p_slGetFeatureRequirements || !p_slSetVulkanInfo || !p_slEvaluateFeature || !p_proxyDeviceProcAddr) {
        DLOG("[dlss] sl.interposer.dll: entry points missing\n");
        return false;
    }
    static wchar_t plugin_dir[MAX_PATH];
    wcscpy(plugin_dir, dir);
    static const wchar_t *paths[1] = {plugin_dir};
    static sl::Feature features[] = {sl::kFeatureDLSS};
    sl::Preferences pref{};
    pref.showConsole = false;
    pref.logLevel = verbose ? sl::LogLevel::eVerbose : sl::LogLevel::eDefault;
    pref.logMessageCallback = sl_log;
    pref.pathsToPlugins = paths;
    pref.numPathsToPlugins = 1;
    pref.pathToLogsAndData = nullptr;
    pref.flags = sl::PreferenceFlags::eDisableCLStateTracking | sl::PreferenceFlags::eUseManualHooking |
                 sl::PreferenceFlags::eUseFrameBasedResourceTagging;
    pref.featuresToLoad = features;
    pref.numFeaturesToLoad = 1;
    pref.engine = sl::EngineType::eCustom;
    pref.engineVersion = "mikado";
    pref.projectId = "8d2f6c41-3b7e-4a95-b1d0-6e9c5f2a7d13";
    pref.renderAPI = sl::RenderAPI::eVulkan;
    sl::Result r = p_slInit(pref, sl::kSDKVersion);
    if (r != sl::Result::eOk) { DLOG("[dlss] slInit failed: %d\n", (int)r); return false; }
    r = p_slGetFeatureRequirements(sl::kFeatureDLSS, reqs);
    if (r != sl::Result::eOk) { DLOG("[dlss] the DLSS plugin did not load: %d\n", (int)r); return false; }
    sl_ok = true;
    DLOG("[dlss] Streamline loaded: %u instance / %u device extensions, %u + %u extra queues\n", reqs.vkNumInstanceExtensions,
         reqs.vkNumDeviceExtensions, reqs.vkNumGraphicsQueuesRequired, reqs.vkNumComputeQueuesRequired);
    return true;
}

int mk_dlss_instance_exts(const char **out, int max) {
    int n = 0;
    for (uint32_t i = 0; sl_ok && i < reqs.vkNumInstanceExtensions && n < max; i++) out[n++] = reqs.vkInstanceExtensions[i];
    return n;
}

int mk_dlss_device_exts(const char **out, int max) {
    int n = 0;
    for (uint32_t i = 0; sl_ok && i < reqs.vkNumDeviceExtensions && n < max; i++) out[n++] = reqs.vkDeviceExtensions[i];
    return n;
}

// The device's features DLSS needs, OR-ed into the ones given.
void mk_dlss_device_features(VkPhysicalDeviceVulkan12Features *f12, VkPhysicalDeviceVulkan13Features *f13) {
    if (!sl_ok) return;
    VkPhysicalDeviceVulkan12Features a = sl::getVkPhysicalDeviceVulkan12Features(reqs.vkNumFeatures12, reqs.vkFeatures12);
    VkPhysicalDeviceVulkan13Features b = sl::getVkPhysicalDeviceVulkan13Features(reqs.vkNumFeatures13, reqs.vkFeatures13);
    VkBool32 *d = &f12->samplerMirrorClampToEdge, *s = &a.samplerMirrorClampToEdge;
    for (size_t i = 0; i < (sizeof a - offsetof(VkPhysicalDeviceVulkan12Features, samplerMirrorClampToEdge)) / sizeof(VkBool32); i++) d[i] |= s[i];
    d = &f13->robustImageAccess; s = &b.robustImageAccess;
    for (size_t i = 0; i < (sizeof b - offsetof(VkPhysicalDeviceVulkan13Features, robustImageAccess)) / sizeof(VkBool32); i++) d[i] |= s[i];
}

void mk_dlss_queues(uint32_t *graphics, uint32_t *compute) {
    *graphics = sl_ok ? reqs.vkNumGraphicsQueuesRequired : 0;
    *compute = sl_ok ? reqs.vkNumComputeQueuesRequired : 0;
}

// After vkCreateDevice: the device for Streamline (its queues from index 1 of the family on).
bool mk_dlss_device_created(VkInstance inst, VkPhysicalDevice phys, VkDevice dev, uint32_t family) {
    if (!sl_ok) return false;
    sl::VulkanInfo info{};
    info.device = dev;
    info.instance = inst;
    info.physicalDevice = phys;
    info.graphicsQueueFamily = family;
    info.graphicsQueueIndex = 1;
    info.computeQueueFamily = family;
    info.computeQueueIndex = 1 + reqs.vkNumGraphicsQueuesRequired;
    sl::Result r = p_slSetVulkanInfo(info);
    if (r != sl::Result::eOk) { DLOG("[dlss] slSetVulkanInfo failed: %d\n", (int)r); sl_ok = false; return false; }
    sl::AdapterInfo ai{};
    ai.vkPhysicalDevice = phys;
    r = p_slIsFeatureSupported(sl::kFeatureDLSS, ai);
    if (r != sl::Result::eOk) { DLOG("[dlss] DLSS is not supported on this GPU / driver: %d\n", (int)r); return false; }
    void *f = nullptr;
    if (p_slGetFeatureFunction(sl::kFeatureDLSS, "slDLSSSetOptions", f) != sl::Result::eOk || !f) { DLOG("[dlss] slDLSSSetOptions missing\n"); return false; }
    p_slDLSSSetOptions = (PFun_slDLSSSetOptions *)f;
    f = nullptr;
    if (p_slGetFeatureFunction(sl::kFeatureDLSS, "slDLSSGetOptimalSettings", f) == sl::Result::eOk) p_slDLSSGetOptimalSettings = (PFun_slDLSSGetOptimalSettings *)f;
    dlss_ok = true;
    DLOG("[dlss] DLSS Super Resolution ready\n");
    return true;
}

// Streamline's proxies for the swapchain calls it intercepts (null: call Vulkan directly).
PFN_vkVoidFunction mk_dlss_proxy(VkDevice dev, const char *name) {
    if (!sl_ok || !p_proxyDeviceProcAddr) return nullptr;
    return p_proxyDeviceProcAddr(dev, name);
}

bool mk_dlss_available(void) { return dlss_ok; }

static const sl::DLSSMode MODES[] = {sl::DLSSMode::eDLAA, sl::DLSSMode::eMaxQuality, sl::DLSSMode::eBalanced, sl::DLSSMode::eMaxPerformance};

static sl::DLSSOptions options(int mode, int preset, uint32_t out_w, uint32_t out_h) {
    sl::DLSSOptions o{};
    o.mode = MODES[mode >= 0 && mode <= 3 ? mode : 1];
    // DLSS 4.5 = 2nd-generation transformer (preset M), DLSS 4 = transformer (preset K)
    sl::DLSSPreset p = preset == 1 ? sl::DLSSPreset::ePresetK : sl::DLSSPreset::ePresetM;
    o.dlaaPreset = o.qualityPreset = o.balancedPreset = o.performancePreset = o.ultraPerformancePreset = p;
    o.outputWidth = out_w;
    o.outputHeight = out_h;
    o.colorBuffersHDR = sl::Boolean::eFalse;  // (the 3DS's picture: LDR)
    return o;
}

// The render size DLSS wants for a mode and an output size, 0 when it can't tell.
bool mk_dlss_optimal(int mode, int preset, uint32_t out_w, uint32_t out_h, uint32_t *render_w, uint32_t *render_h) {
    if (!dlss_ok || !p_slDLSSGetOptimalSettings) return false;
    sl::DLSSOptimalSettings s{};
    if (p_slDLSSGetOptimalSettings(options(mode, preset, out_w, out_h), s) != sl::Result::eOk) return false;
    *render_w = s.optimalRenderWidth;
    *render_h = s.optimalRenderHeight;
    return true;
}

static sl::Resource tex(const MkImage *b, VkImageUsageFlags usage) {
    sl::Resource r(sl::ResourceType::eTex2d, (void *)b->image, nullptr, (void *)b->view, (uint32_t)VK_IMAGE_LAYOUT_GENERAL);
    r.width = b->width;
    r.height = b->height;
    r.nativeFormat = b->format;
    r.mipLevels = 1;
    r.arrayLayers = 1;
    r.flags = 0;
    r.usage = usage;
    return r;
}

// One evaluation into the command buffer: colour, depth (R32 float, 0 near .. 1 far) and motion vectors (pixels, from
// this frame to the last, RG16F) at render size; output at output size. jitter in pixels.
bool mk_dlss_evaluate(VkCommandBuffer cb, const MkImage *color, const MkImage *depth, const MkImage *mv, const MkImage *out,
                      float jitter_x, float jitter_y, int reset, int mode, int preset) {
    if (!dlss_ok) return false;
    static uint32_t frame;
    sl::FrameToken *token = nullptr;
    uint32_t fi = frame++;
    if (p_slGetNewFrameToken(token, &fi) != sl::Result::eOk || !token) return false;
    sl::ViewportHandle vp(0);
    sl::Constants c{};
    sl::float4x4 id;
    for (int r = 0; r < 4; r++) id.row[r] = sl::float4(r == 0, r == 1, r == 2, r == 3);
    c.cameraViewToClip = id;
    c.clipToCameraView = id;
    c.clipToLensClip = id;
    c.clipToPrevClip = id;
    c.prevClipToClip = id;
    c.jitterOffset = sl::float2(jitter_x, jitter_y);
    // motion vectors in pixels of the render size
    c.mvecScale = sl::float2(1.0f / (float)color->width, 1.0f / (float)color->height);
    c.cameraPinholeOffset = sl::float2(0, 0);
    c.cameraPos = sl::float3(0, 0, 0);
    c.cameraUp = sl::float3(0, 1, 0);
    c.cameraRight = sl::float3(1, 0, 0);
    c.cameraFwd = sl::float3(0, 0, 1);
    c.cameraNear = 0.1f;
    c.cameraFar = 1000.0f;
    c.cameraFOV = 0.785f;
    c.cameraAspectRatio = (float)color->width / (float)color->height;
    c.motionVectorsInvalidValue = 0;
    c.depthInverted = sl::Boolean::eFalse;
    c.cameraMotionIncluded = sl::Boolean::eTrue;
    c.motionVectors3D = sl::Boolean::eFalse;
    c.reset = reset ? sl::Boolean::eTrue : sl::Boolean::eFalse;
    if (p_slSetConstants(c, *token, vp) != sl::Result::eOk) return false;
    static int logged;
    if (!logged++) DLOG("[dlss] model %s (preset %s), mode %d, %ux%u -> %ux%u\n", preset == 1 ? "4" : "4.5", preset == 1 ? "K" : "M", mode,
                        color->width, color->height, out->width, out->height);
    if (p_slDLSSSetOptions(vp, options(mode, preset, out->width, out->height)) != sl::Result::eOk) return false;
    sl::Resource rc = tex(color, VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_STORAGE_BIT);
    sl::Resource rd = tex(depth, VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_STORAGE_BIT);
    sl::Resource rm = tex(mv, VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_STORAGE_BIT);
    sl::Resource ro = tex(out, VK_IMAGE_USAGE_STORAGE_BIT | VK_IMAGE_USAGE_SAMPLED_BIT);
    sl::Extent ein{0, 0, color->width, color->height}, eout{0, 0, out->width, out->height};
    sl::ResourceTag tags[4] = {sl::ResourceTag(&rc, sl::kBufferTypeScalingInputColor, sl::ResourceLifecycle::eValidUntilPresent, &ein),
                               sl::ResourceTag(&rd, sl::kBufferTypeDepth, sl::ResourceLifecycle::eValidUntilPresent, &ein),
                               sl::ResourceTag(&rm, sl::kBufferTypeMotionVectors, sl::ResourceLifecycle::eValidUntilPresent, &ein),
                               sl::ResourceTag(&ro, sl::kBufferTypeScalingOutputColor, sl::ResourceLifecycle::eValidUntilPresent, &eout)};
    if (p_slSetTagForFrame(*token, vp, tags, 4, (sl::CommandBuffer *)cb) != sl::Result::eOk) return false;
    const sl::BaseStructure *inputs[] = {&vp};
    sl::Result r = p_slEvaluateFeature(sl::kFeatureDLSS, *token, inputs, 1, (sl::CommandBuffer *)cb);
    if (r != sl::Result::eOk) { static int n; if (n++ < 5) DLOG("[dlss] evaluate failed: %d\n", (int)r); return false; }
    return true;
}

}  // extern "C"
