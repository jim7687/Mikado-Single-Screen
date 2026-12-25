# Vulkan headers (Khronos)

`include/vulkan` and `include/vk_video`: the C headers of [Vulkan-Headers](https://github.com/KhronosGroup/Vulkan-Headers)
(`VK_HEADER_VERSION` 363), unchanged, licensed `Apache-2.0 OR MIT` (see `LICENSE` and each file's SPDX line).

[MIKADO] T151: only the DLSS bridge (`third_party/zakuro/crates/zakuro-gpu/dlss/dlss.cpp`) uses them, so it builds with
any MinGW-w64 (WinLibs has no Vulkan headers; MSYS2 has them only with `mingw-w64-ucrt-x86_64-vulkan-headers`).
