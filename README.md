# Sky Wallpaper

A lightweight live wallpaper engine for Windows. Sky Wallpaper plays a video as your desktop background using the GPU video decoder, with memory usage far below other live-wallpaper apps — typically a few megabytes, not hundreds.

## Table of contents

- [What's new in 1.2.11](#whats-new-in-1211)
- [What's new in 1.2.10](#whats-new-in-1210)
- [What's new in 1.2.9](#whats-new-in-129)
- [What's new in 1.2.8](#whats-new-in-128)
- [What's new in 1.2.7](#whats-new-in-127)
- [Why Sky Wallpaper](#why-sky-wallpaper)
- [Features](#features)
- [System requirements](#system-requirements)
- [Installation](#installation)
- [How to use it](#how-to-use-it)
- [How the low memory usage works](#how-the-low-memory-usage-works)
- [Display paths and fallback](#display-paths-and-fallback)
- [Building from source](#building-from-source)
- [FAQ](#faq)
- [Status / roadmap](#status--roadmap)
- [License](#license)

## What's new in 1.2.11

- **Unified borderless Studio window bar (no detached native bar or top gap):** switched back to `.with_decorations(false)` with a custom Win32 `GWLP_WNDPROC` subclass (`install_borderless_frame`, `borderless_wndproc`) that strips `WS_CAPTION | WS_THICKFRAME | WS_BORDER | WS_DLGFRAME` and redundant extended frame styles, sets `SWP_FRAMECHANGED` once, handles `WM_STYLECHANGING` and `WM_NCCALCSIZE` (keeping client area flush at `(0, 0)` without winit's 1px shadow hack or the Win10 Intel HD 23px OpenGL offset), clamps maximize bounds to `rcWork` via `WM_GETMINMAXINFO`, and handles edge resize manually via `SetCapture`. Removed unused `window-vibrancy` dependency. Renders crisp vector `— □ ×` controls separated from the Sun/Moon toggle, single header/footer hairlines, and a 1px outer border when unmaximized.
- **Samples search & sorting:** added instant multi-token case-insensitive search (matching sample name, author, `@author`, and display name) with vector magnifying glass icon, inline clear `×`, `Ctrl+F` focus, `Esc` clear, `SampleSort` dropdown (`Popular`, `Downloads`, `Likes`, `Name`), match counter, empty-search card with clear button, aligned `30px` toolbar height, and 9 new translated keys across all 15 languages.
- **Whole-app optimizations:**
  - **Studio:** cached normalized library paths (`LibEntry.norm_key`) to eliminate per-frame `canonicalize()` syscalls, zero-alloc `display_name_str`, async `DEFAULT_BG` decode released once a hero thumbnail loads, tightened hero spacing, bounded sample thumbnail concurrency (`MAX_INFLIGHT_THUMBS = 6`), and borrowed `online::sample_id`.
  - **Networking & cache:** pooled WinHTTP session (`OnceLock`), streaming 64 KB downloads to `.part` with incremental CNG SHA-256 (`BCryptCreateHash` / `BCryptHashData` / `BCryptFinishHash`), and persistent FNV-1a sample thumbnail disk cache (`sample-thumbs/*.img`, max 5 MB/file, auto-pruned above 200 entries) on both Windows and Linux.
  - **Player & Common:** adaptive `rwp-player` working-set trim (`60s` interval with `4 MB` hysteresis to prevent 10s page-fault storms on integrated GPUs), hoisted `monitor_rect` and deferred DWM `is_cloaked` RPC in `watch.rs`, fixed-array `[&'static str; 14]` i18n lookup table, and zero-allocation `v2::validate_nals`.
- **Version metadata:** updated workspace version, installer scripts, and `FileVersion` / `ProductVersion` for `rwp-studio.exe`, `rwp-player.exe`, and `rwp-switcher.exe` to 1.2.11.

## What's new in 1.2.10

- **Windows 10/11 native window frame (fixes 23px black top bar, taskbar clipping & click offset):** switched Windows builds back to native OS window decorations (`.with_decorations(cfg!(windows))`) with dynamic DWM dark/light title bar syncing (`DWMWA_USE_IMMERSIVE_DARK_MODE`, plus Win11 `DWMWA_CAPTION_COLOR` / `DWMWA_TEXT_COLOR`). Eliminates the well-known Windows 10 + Intel HD Graphics OpenGL borderless offset bug where the rendered surface shifted ~23px downward, clipped the status bar behind the taskbar, and misaligned mouse clicks. Removed duplicate custom min/max/close buttons, `title_drag`, and `resize_edges` on Windows (Linux keeps the custom borderless bar).
- **Default size tuned for `1366×768`:** lowered default inner size to `960×640` (min `680×520`) so the full window + native title bar fits comfortably above the taskbar on 768p laptops.
- **Version metadata:** updated workspace version, installer scripts, and `FileVersion` / `ProductVersion` for `rwp-studio.exe`, `rwp-player.exe`, and `rwp-switcher.exe` to 1.2.10.

## What's new in 1.2.9

- **Opaque theme & clean hero fade:** disabled Windows acrylic translucency (`.with_transparent(false)` and removed `window_vibrancy::apply_acrylic`) and switched Dark/Light `surface`, `surface_hover`, and `header_bg` to solid opaque colors; removed the opaque `bottom_fade` slab so the hero image and left scrim fade cleanly to transparent with no gray wash or dark horizontal band.
- **Empty-library layout fixed:** moved `Start your journey` out of the fixed hero backdrop into normal vertical layout above the empty-library hint (no text collision), added a subtle shadowed hero heading for `Library` across Dark and Light modes, and tightened empty-state spacing so `960×680` fits cleanly without an unnecessary scrollbar.
- **Clearer interactive controls:** styled conversion FPS presets (`15`, `30`, `60`, `120`, `240`) as distinct pill buttons, disabled `Delete all data` when the library is empty (`0 KB`), strengthened the `+ Add video...` card border/text, widened the `title_drag` exclusion zone for top-right window buttons, and added a hover tooltip when `SKY_GH_CLIENT_ID` is missing in a build.
- **Automated release uploads:** GitHub Actions (`release.yml` and `linux.yml`) now upload `SkyWallpaper-*-setup.exe`, `SkyWallpaper-*-x86_64.AppImage`, and `sky-wallpaper-open-source-*.zip` directly to GitHub Releases on `v*` tag pushes or manual `release_tag` dispatch.
- **Version metadata:** updated workspace version, installer scripts, and `FileVersion` / `ProductVersion` for `rwp-studio.exe`, `rwp-player.exe`, and `rwp-switcher.exe` to 1.2.9.

## What's new in 1.2.8

- **Window controls fixed:** Minimize, Maximize/Restore, and Close buttons now render as crisp vector icons pinned at the top-right corner with layout hysteresis (never pushed off-screen or replaced by missing glyphs), and top-right `resize_edges` no longer steals Close clicks.
- **Remove & Delete fixed:** redesigned library cards into vertical layouts with dedicated non-overlapping `Apply` / `In use` / `Remove` / `Delete` footers; `worker::delete_one` now compares normalized paths against both live `StatusInfo.wallpaper` and latest `settings.json`, unloads before removing, and deletes `.jpg` sidecars only after `.rwp` deletion succeeds; `delete_all` reports partial failures and cleans thumbnails per deleted file.
- **Dark / Light / System theme:** added `ThemeMode` (`Dark`, `Light`, `System`, default `Dark`) in Settings → Appearance plus a quick Sun/Moon toggle in the title bar, new semantic `theme.rs` palette with WCAG-verified contrast, fixed dark `.strong()` headings (`widgets.active.fg_stroke.color`), fixed stuck `override_text_color` on reset, and added 25 translated UI keys across all 15 languages.
- **Performance & bugfixes:** async background decoding and bounded LRU caches for library thumbnails (`640×360`), hero backdrop (`1280×720`, generation-guarded), sample thumbnails, and avatars; `lib_thumb_failed` cache; streaming Linux sample downloads via `curl -o`; separated `UiMsg::BgError` from `UiMsg::Info`; independent `autostart_dirty` tracking; read-only `autostart_enabled()`; Linux `studio.log` persistence and font fallback for Vietnamese diacritics; unified `is_auth_expired_error`; async submit file picker; Escape-to-close modals.
- **Version metadata:** updated workspace version, installer scripts, and `FileVersion` / `ProductVersion` for `rwp-studio.exe`, `rwp-player.exe`, and `rwp-switcher.exe` to 1.2.8.

## What's new in 1.2.7

**Real RAM, not "commit".** All RAM numbers below are physical RAM actually in use - the **Memory** column in Task Manager (private working set) - not the virtual "commit" / "private bytes" figure. VRAM (GPU dedicated/shared) is reported separately and is not counted as RAM. Closing the Studio window (UI off) exits the Studio process completely; only the small background player stays.

| What is running | Real RAM (Task Manager Memory column) | Total working set (incl. shared DLLs) | VRAM / GPU (not RAM) |
|---|---|---|---|
| Studio open - idle, empty library | **~70-71 MB** | ~107 MB | 26 MB dedicated + 9 MB shared |
| Studio open - library with 80 videos | **~80 MB** | ~116 MB | 36 MB dedicated + 13 MB shared |
| Studio open - Samples tab (59 samples) | **~85-88 MB** | ~127-132 MB | 30-37 MB dedicated + 9-13 MB shared |
| UI closed - background player only, idle/paused | **under 5 MB** (~0.1-1.3 MB measured) | ~0.4-3.6 MB | - |
| UI closed - background player playing 4K H.265 wallpaper | **~4.5 MB** | 6 MB | ~80 MB dedicated + 9.5 MB shared |
| Studio closed | **0 MB** (process exits) | 0 MB | - |

- **Why "commit" can look huge:** commit / private bytes (for example ~105-132 MB while Studio is open, or ~178-186 MB for the idle background player) is virtual memory Windows has reserved and promised, not physical RAM in use. Pages that are never touched are not loaded into RAM. The real usage is the Memory column above.
- **Background engine with the UI off:** the player alone stays under 5 MB in Task Manager's Memory column when idle or paused (typically ~1-3 MB; ~0.1-1.3 MB private working set measured here), and uses about 11.5 MB while playing a 4K H.265 wallpaper - the rest is VRAM, not RAM.
- **Studio stays idle at zero redraw cost:** the status watcher now wakes Studio and redraws only when the player state actually changes, instead of repainting once per second while idle. One short timed settle frame (~1.5 s after the first frame) lets the graphics driver release the startup buffers, so idle Studio settles to ~70-71 MB real RAM (~107 MB working set including shared DLLs, ~9 MB GPU shared) with no periodic CPU usage.
- **Lighter Samples tab:** sample thumbnails and author avatars are fetched and decoded only for cards near the viewport. Sample thumbnails are bounded by a 16-entry texture LRU (compressed bytes stay cached for instant scroll-back); avatars are downscaled to at most 160x160 (GitHub identicons are 420x420) and kept in a separate 16-entry LRU. In a 59-sample test the Samples tab settles at ~85-88 MB real RAM (down from ~105 MB in 1.2.6) and ~30-37 MB GPU dedicated memory (down from ~62 MB), and stops redrawing once loaded.
- **Lower Studio UI overhead:** the title-bar logo uses a 64x64 downsample instead of the 256x256 source, library card keys and tooltip lines are precomputed once, off-screen library and sample cards skip painting and hover work, the backdrop borrows its texture handle instead of cloning it every frame, and the profile view no longer clones profile data each frame.
- **Version metadata:** updated `FileVersion` / `ProductVersion` (and numeric `FILEVERSION` / `PRODUCTVERSION`) for `rwp-studio.exe`, `rwp-player.exe`, and `rwp-switcher.exe` to 1.2.7.

## What's new in 1.2.6

- **Studio RAM fix for large libraries:** library thumbnails were uploaded as full-size 1600×900 textures and cached forever, so every added video permanently consumed GPU/RAM and memory kept climbing and jumping as the library grew. Thumbnails are now downscaled to at most 640×360, only the cards actually visible in the window are loaded, and the cache is a bounded LRU (24 thumbnails) whose evicted textures are freed immediately — deleting a video or the whole library releases its textures too. The selected-video backdrop is kept as a single separate full-resolution texture, and online sample thumbnails use their own cache.
- **Lower player memory:** sequential read buffer reduced from 32 KB to 16 KB, the 4 KB `.rwp` header is read on the stack, IPC buffers are reused across requests, the executable path is cached once, and the frame buffer grows lazily to the actual frame size instead of reserving the largest frame up front (Windows and Linux).
- **Version metadata:** updated `FileVersion` / `ProductVersion` (and numeric `FILEVERSION` / `PRODUCTVERSION`) for `rwp-studio.exe`, `rwp-player.exe`, and `rwp-switcher.exe` to 1.2.6.

## What's new in 1.2.5

- **Frame-exact pause/resume (zero frame drift):** the player now uses a deterministic integer (128-bit) playhead anchored to one QPC timestamp instead of accumulating timer deltas. Pausing freezes the exact frame on screen and resumes at the very next frame — never repeating the frozen frame, never skipping one, regardless of timer jitter or how long the pause lasts. All scheduling arithmetic uses rational frame periods (no floating-point drift, no `nearest` rounding), so a 23.976 / 24 / 30 / 60 / 120 / 240 FPS video stays locked to its timeline even after hours of playback. Playback on Linux uses the same playhead model with a monotonic clock.
- **Instant pause (event-driven):** WinEvent hooks for exactly two events (`EVENT_SYSTEM_FOREGROUND`, `EVENT_SYSTEM_MINIMIZEEND`) plus `WM_POWERBROADCAST` trigger the pause check immediately (< 1 ms) instead of waiting for the 400 ms status poll; the poll remains only as a safety net.
- **Post-update fixes (rebuilt 2026-12-28):** playback now always starts at frame 0 even if the playhead drifted while the player was hard-paused without a surface (fixes "apply does nothing" after updating); the quick-switch overlay is skipped while a fullscreen game/app is in the foreground and is force-closed after 20 seconds, so it can never steal focus or leave a topmost window over a game.
- **Friendlier codec errors:** missing-decoder failures such as `0xC00D5212` (`MF_E_TOPO_CODEC_NOT_FOUND`) now explain which codecs to install (HEVC / AV1 / VP9 Video Extensions from Microsoft Store).
- **Studio startup diagnostics:** if the OpenGL UI cannot start (very old GPUs / Microsoft Basic Display Adapter), Studio writes `studio.log` next to `settings.json` and shows a clear Windows message box instead of silently failing.
- **Self-healing autostart:** `autostart_enabled()` verifies the `Run` registry value and rewrites it automatically when it points to an old or missing `rwp-player.exe` path.
- **Sample download counts fixed:** GitHub's unauthenticated API allows only 60 requests/hour per IP (shared NATs exhaust it quickly, so counts showed 0). Counts now come from the Apps Script stats endpoint (server-side token, cached 10 minutes — requires redeploying the updated `Code.gs`), then the signed-in user's token, then cached `downloads.json`.
- **GitHub sign-in stays signed in (rebuilt again 2026-12-28):** GitHub App tokens expire every 8 hours and refresh tokens are single-use, so parallel token checks from the profile/stats threads could consume each other's refresh token and sign you out (`Cần đăng nhập GitHub lại`). Token validation/refresh is now serialized with a short cache and always keeps the rotated refresh token; profile cards/avatars use the signed-in API quota (5000/h), a 7-day local cache, and `github.com/<user>.png` when signed out — never the anonymous API (60 requests/hour per IP) that produced `HTTP 403` profile errors. A token that expires right before a like/name/upload request is refreshed and retried once instead of logging you out.

## What's new in 1.2.3

- **3D quick-switcher overlay (`rwp-switcher`):** press global hotkeys (`Ctrl+Alt+Right` / `Ctrl+Alt+Left` by default) to browse and switch wallpapers in a smooth 3D carousel without opening Studio.
- **Smoother switcher transitions:** cached GDI text masks (rendered only when selection changes), exact trapezoid scanline clipping per 3D card, dirty-row buffer clearing, stack-allocated slot sorting, center-first thumbnail loading, and avoiding redundant layered window updates.
- **Global hotkeys & theme customization:** configure next/previous wallpaper hotkeys and customize Studio background and text colors in Settings.

- **Linux support (VA-API + Wayland DMA-BUF multi-monitor + X11 fallback):** XDG data paths and Unix Domain Socket IPC in `rwp-common`, one-shot `ffmpeg` conversion backend (`rwp-compiler::ffmpeg`) enabling `rwp-pack pack` on Linux with automatic H.265 → H.264 fallback, full `rwp-studio` Linux build, minimal `rwp-player` Linux GPU backend (`linux_va.c` direct `libva` H.264/HEVC slice decode + `linux_wayland.rs` `zwlr_layer_shell_v1` + `wp_viewporter` cover-crop + multi-monitor `sync_all_monitors` + `zwp_linux_dmabuf_v1` zero-copy display + X11 VA-API `vaPutSurface` fallback, zero ffmpeg/mpv/GStreamer/OpenGL/Vulkan overhead), distro-aware H.264/H.265 setup script (`linux/install.sh`), and `SkyWallpaper-1.2.5-x86_64.AppImage` on the `v1.2.5` release (built on Ubuntu 22.04 / glibc 2.35, CI-verified; live GPU testing feedback welcome). See [`linux/README.md`](linux/README.md) for architecture details.

## What's new in 1.2.2

- **120 FPS & 240 FPS support:** added 120 FPS and 240 FPS options for both video conversion and playback frame rate (alongside 15, 30, and 60 FPS).
- **Smart Efficiency mode (EcoQoS):** the background player automatically enables Windows EcoQoS (`ProcessPowerThrottling`) when idle, paused, or playing at ≤ 60 FPS to keep memory and power usage low, and automatically disables it at 120 / 240 FPS to avoid frame drops on E-cores.
- **Lower, steadier memory usage:**
  - Reduced the sequential read buffer from 512 KB to 32 KB (while keeping a 512 KB write buffer for fast conversion).
  - Streamed frame index validation in 4 KB chunks instead of allocating the full raw index buffer.
  - Eliminated per-window `String` allocations when checking fullscreen/maximized windows.
  - Added `HeapCompact` to `trim_memory()`, triggered once immediately after the first loop completes and then only when private working set is ≥ 5 MB (checked every 10 seconds).
- **Version metadata:** updated `FileVersion` / `ProductVersion` in `rwp-player.exe` and `rwp-studio.exe` to match the release version.

## Why Sky Wallpaper

Most live-wallpaper apps keep a large, general-purpose render engine resident in memory the entire time, even when all they're actually doing is looping a video clip. That engine usually brings along a browser renderer, a scripting runtime, a physics/particle system, or all three — useful for interactive wallpapers, but pure overhead for the common case of "just play this video on my desktop."

Sky Wallpaper's background player is a minimal, purpose-built Win32 process built directly on the Direct3D 11 video decoder (DXVA) and DirectComposition. It does exactly one job: decode a pre-converted, GPU-ready video and present each frame to the desktop. There is no browser engine, no general scripting runtime, no physics engine, and no extra compositing layers — which is why its memory footprint is measured in single-digit megabytes instead of tens or hundreds.

| App | Typical RAM (background/player process) |
|---|---|
| Wallpaper Engine | ~20–60 MB |
| Lively Wallpaper | ~150–330 MB |
| **Sky Wallpaper** | **under 5 MB idle/paused (~0.1-3.6 MB); ~11.5 MB while playing 4K H.265 (VRAM not counted)** |

Notes on that table:
- The Wallpaper Engine / Lively figures are commonly reported public numbers for those apps, not measured side-by-side on the identical machine in this repo — treat them as context for scale, not a controlled lab benchmark.
- Sky Wallpaper figures are physical RAM in Task Manager's Memory column (private working set) with the Studio UI closed; the virtual commit figure (~178 MB for the idle player) is reserved virtual memory, not RAM in use. Idle/paused is under 5 MB (measured ~0.1-1.3 MB private working set, ~0.4-3.6 MB total working set); playing a 4K H.265 wallpaper uses ~11.5 MB RAM plus ~80 MB of GPU VRAM. Measured on one Windows 11 x64 machine; actual values vary with resolution, frame rate and driver.

## Features

- **Add any video as wallpaper.** Pick an `.mp4`, `.mkv`, or other video file Windows can decode, and Sky Wallpaper converts it once into a GPU-ready format (H.264 or H.265). The converted copy — not the original file — is what gets played on loop as your desktop background, so playback is smooth and cheap on CPU regardless of the source file's original codec or container.
- **Resolution control.** Convert at 720p, 1080p, 2K, 4K, or set a custom resolution. Higher resolutions look sharper on large/high-DPI monitors but use more disk space per video. H.265 produces smaller files than H.264 at the same resolution and quality; if your PC's GPU can't encode H.265, the converter automatically falls back to H.264 so conversion still succeeds.
- **Adjustable playback frame rate.** Choose 15, 30, 60, 120, or 240 FPS for playback (capped by your monitor's refresh rate). Lower frame rates reduce CPU/GPU load, which is useful on laptops running on battery or on lower-powered machines.
- **Library management.** Every video you've converted shows up in the Library tab with its resolution, codec, frame rate, duration, and disk space used. You can:
  - Switch which one is active as your current wallpaper with a single click ("In use").
  - Delete a single wallpaper you no longer want, freeing its disk space immediately (the app shows you how much space was freed).
  - Delete all converted data at once if you want to start fresh.
- **Community samples.** Sign in with GitHub, browse and add sample videos, submit your own for review, open uploader profiles, set a display name, like videos, and see download counts.
- **Optional multi-monitor sync.** Show the same wallpaper across all connected monitors (off by default).
- **In-app updates.** Automatically checks for new releases on GitHub and verifies SHA-256 before installing.
- **Transparent about disk and memory usage.** The Library screen shows total disk space in use and where the cache folder lives on disk (`%LOCALAPPDATA%\RustWallpaper\cache`). The status bar at the bottom of the window shows the current playback frame position and the background player's live RAM usage in real time — the number isn't just a marketing claim, you can watch it yourself while it's running.
- **English, Vietnamese and 13 other interface languages.** Switch the display language from Settings at any time; takes effect immediately.
- **Runs as a separate background process.** The video player that actually renders the wallpaper is a different, lightweight process from the Studio window you interact with. Closing the Studio UI does not stop the wallpaper — it keeps playing in the background using its own small footprint.
- **No administrator rights required.** The installer installs to your user profile (`%LOCALAPPDATA%\Programs\Sky Wallpaper`), so it works on managed/restricted Windows accounts too.

## System requirements

### Windows
- Windows 10 or Windows 11, 64-bit.
- A GPU with hardware video decode support (practically any GPU from the last decade qualifies; this is the same decoder Windows itself uses to play video).
- No specific RAM/CPU minimums beyond what's needed to run Windows itself — the app's own footprint is a few megabytes.

### Linux (`SkyWallpaper-1.2.11-x86_64.AppImage`)
- `ffmpeg` (only used during one-time conversion, 0 MB background RAM), `libva` / VA-API GPU drivers, and either a Wayland compositor supporting `zwlr_layer_shell_v1` + `zwp_linux_dmabuf_v1` v3+ (with optional `wp_viewporter` for cover-crop scaling and multi-monitor sync) or an X11 session with VA-API (`vaPutSurface` fallback).
- Download `SkyWallpaper-1.2.11-x86_64.AppImage` from the `v1.2.11` [Releases](../../releases) page, run `chmod +x SkyWallpaper-1.2.11-x86_64.AppImage && ./SkyWallpaper-1.2.11-x86_64.AppImage` (built on Ubuntu 22.04 / glibc 2.35, CI-verified; bundles the XKB libraries needed for X11 startup; live GPU feedback welcome).
- Run [`linux/install.sh`](linux/install.sh) (`--codecs`) to auto-detect your distro (`apt`, `pacman`, `dnf` with confirmation for RPM Fusion, or `zypper`) and verify H.264 / H.265 hardware decode profiles via `vainfo`. See [`linux/README.md`](linux/README.md).

## Installation

1. Go to the [Releases](../../releases) page and download `SkyWallpaper-1.2.11-setup.exe`.
2. Run the installer. It does **not** require administrator rights and installs under your own user profile.
3. Launch **Sky Wallpaper** from the Start menu (or let the installer's finish screen launch it for you).
4. Go to **Library → Add video...**, pick a video file from your PC.
5. Choose the target resolution and max FPS (or use the defaults) and confirm. The app converts the video once — this can take anywhere from a few seconds to a couple of minutes depending on the video's length and your chosen resolution.
6. Once conversion finishes, the video is applied as your desktop wallpaper automatically and marked "In use" in the Library.

> **Note on Windows SmartScreen / Smart App Control:** Current installers are not yet digitally signed, so Windows 11 Smart App Control or SmartScreen may block or warn on them. Automated Windows builds via GitHub Actions are set up, and an application for free open-source code signing through the **SignPath Foundation** is pending review. You can also verify release SHA-256 digests on the Releases page or build from source.

## How to use it

- **Switch wallpapers:** open Library, click "In use" on any other converted video in your list to make it the active wallpaper.
- **Free up disk space:** click "Delete" on a video you no longer want, or "Delete all data" to clear everything in the cache folder and start over.
- **Change playback smoothness vs. battery life:** go to Settings → Playback frame rate, pick 15/30/60/120/240 FPS.
- **Change quality vs. disk space for future conversions:** go to Settings → Conversion resolution.
- **Change the app's display language:** go to Settings → Language.
- **Check it's actually running and how much it's using:** look at the status bar at the bottom of the Studio window, or open Task Manager and search "sky" — you should see `Sky Wallpaper - Background` as a separate process from the Studio window.

## How the low memory usage works

The architecture that gets Sky Wallpaper's memory down to single-digit megabytes:

1. **Conversion happens once, up front**, not on every playback. When you add a video, it's transcoded immediately into a GPU-friendly H.264/H.265 stream sized to your target resolution. All the expensive work (decoding the original container/codec, scaling, re-encoding) happens during this one-time conversion step, not during normal playback.
2. **The player is a dedicated, minimal process.** `rwp-player` does nothing except read the converted video, decode it with the GPU through Direct3D 11 / DXVA, and present the decoded frames (see [Display paths and fallback](#display-paths-and-fallback)) — no browser engine, no scripting runtime, no general-purpose UI toolkit loaded into that process.
3. **The Studio UI is a separate process.** The window you interact with to manage your library and settings is a different process from the one actually rendering your wallpaper. You can close the Studio window to get it out of your way, and the wallpaper keeps playing from the lightweight player process alone.
4. **Decoding is GPU-accelerated**, so the CPU and system RAM aren't doing the heavy lifting of video decode — that work happens on dedicated hardware on your GPU, which is also why CPU usage stays low (around 1% in Task Manager during testing) even while actively playing video.
5. **Smart Efficiency mode & trimming.** `rwp-player` enables Windows EcoQoS (`ProcessPowerThrottling`) when idle, paused, or playing at ≤ 60 FPS (and turns it off at 120 / 240 FPS for smoother pacing), uses a compact 16 KB read buffer, keeps its frame buffer ready for instant resume after pausing, and compacts/trims its working set after the first loop or whenever private working set reaches 5 MB.

## Display paths and fallback

After the GPU decodes a frame, the player puts it on the desktop in one of two ways. The choice is automatic.

```mermaid
flowchart TD
    A[Converted video H.264 / H.265] --> B[GPU decoder: NV12 frame]
    B --> C{Decode swapchain accepted?}
    C -- Yes --> D[Primary: decode swapchain]
    C -- No --> E[Fallback: Video Processor converts NV12 to BGRA]
    E --> F[Ordinary composition swapchain]
    D --> G[DirectComposition: desktop wallpaper]
    F --> G
```

- **Primary: decode swapchain.** The decoded frame goes to DirectComposition with no extra copy.
- **Fallback: Video Processor.** Used when the PC rejects the decode swapchain, for example when `CreateDecodeSwapChain` fails with `0x80070057`. It needs extra video memory for two screen-sized buffers, about 17 MB at 1920×1080 (calculated, not measured).
- **Failure during playback.** If showing a frame fails on the primary path, the player retries after a few seconds and uses the fallback until it is restarted.

The fallback has not yet been confirmed on the affected hardware. `%LOCALAPPDATA%\RustWallpaper\player.log` records which path is in use: `Cách hiện: decode swapchain` (primary) or `Cách hiện: Video Processor (dự phòng)` (fallback). To test the fallback on any PC, start `rwp-player.exe` with the environment variable `RWP_FORCE_VP=1`.

## Building from source

The source code is available both as a release asset (`sky-wallpaper-open-source-1.2.11.zip` on the [Releases](../../releases) page) and directly in this repository.

Requirements:
- [Rust](https://www.rust-lang.org/) (stable toolchain, 2021 edition), installed via `rustup`.
- [NSIS](https://nsis.sourceforge.io/) (Nullsoft Scriptable Install System), only needed if you want to produce the `.exe` installer rather than just the raw binaries. Installable via `winget install NSIS.NSIS`.

Build steps (PowerShell, from the repository root):

```powershell
cargo build --release -p rwp-studio -p rwp-player -p rwp-switcher
```

This produces `rwp-studio.exe`, `rwp-player.exe`, and `rwp-switcher.exe` under `target\release\`. To also produce the installer:

```powershell
$bin  = (Resolve-Path "target\release").Path
$icon = (Resolve-Path "crates\rwp-studio\sky.ico").Path
$out  = Join-Path (Get-Location) "SkyWallpaper-1.2.11-setup.exe"
& "C:\Program Files (x86)\NSIS\makensis.exe" "-DBIN=$bin" "-DICON=$icon" "-DOUT=$out" installer\sky-wallpaper.nsi
```

## FAQ

**Does it work with any video file?**
Any video Windows itself can decode (via its built-in codecs) can be added — Sky Wallpaper converts it to its own internal format before playback, so the original file's format doesn't need to match what the player understands directly. Audio in the source video is dropped (wallpapers play silently). Videos with a different aspect ratio are cropped to fill the target resolution.

**How long does conversion take?**
Roughly proportional to the video's length and chosen resolution — as a reference point, an 18.8-second clip converted to 4K/H.265 took under a minute on the developer's machine. Longer videos and higher resolutions take proportionally longer.

**Does closing the app stop the wallpaper?**
Closing the Studio window does not stop playback — the wallpaper is driven by a separate background process. Use the Library to switch to a different wallpaper or stop the current one if you want to change what's shown.

**Why is memory usage so much lower than other wallpaper apps?**
See [How the low memory usage works](#how-the-low-memory-usage-works) above — in short, no general-purpose render/scripting engine is kept resident; the player process only knows how to decode and present one pre-converted video stream.

**Is this open source?**
Yes, MIT licensed — see [Building from source](#building-from-source).

## Status / roadmap

**Shipped in 1.2.11:** unified borderless Studio top bar with Win32 subclass removing `WS_CAPTION | WS_THICKFRAME` (eliminates detached native bar/gap while keeping `rcWork` maximize clamp and fixing the Win10 Intel HD 23px OpenGL offset), Samples multi-token search + sorting (`Ctrl+F`, `Esc`, 15-language i18n), pooled WinHTTP + streaming incremental SHA-256 downloads, sample thumbnail disk cache, adaptive `rwp-player` memory trim hysteresis, `watch.rs` DWM RPC deferral, cached Studio path keys, zero-alloc `validate_nals`, removed unused `window-vibrancy`, and version bump to 1.2.11.

**Shipped in 1.2.10:** native Windows frame with DWM dark/light title bar sync (fixes Windows 10 Intel HD Graphics OpenGL borderless 23px black top bar, taskbar clipping, and mouse hit-test mismatch), default size tuned for 1366×768 laptops (`960×640`), and version bump to 1.2.10.

**Shipped in 1.2.9:** opaque Dark/Light window backdrop (removed Windows acrylic wash and stark hero bottom band), non-overlapping empty-state `Start your journey` layout, readable Light/Dark `Library` heading, pill FPS selector buttons, empty-library guard on `Delete all data`, brighter `+ Add video...` card, `SKY_GH_CLIENT_ID` tooltip, tighter `title_drag` guard, automated release asset uploads in CI, and version bump to 1.2.9.

**Shipped in 1.2.8:** fixed Studio window controls (vector icons, pinned layout, resize hit-test), fixed Remove/Delete card layout and worker path handling, added Dark/Light/System theme system with 15-language strings, async thumbnail/hero/avatar decoding, streaming Linux downloads, Linux Vietnamese font fallback, and version bump to 1.2.8.

**Shipped in 1.2.7:** Studio status watcher only redraws when player state changes (plus one settle frame after startup) for zero idle redraw CPU; real RAM (Task Manager Memory column) settles at ~70-71 MB for idle Studio and ~85-88 MB on the Samples tab (down from ~105 MB in 1.2.6), while the background player alone stays under 5 MB when idle/paused and ~11.5 MB playing 4K H.265 (VRAM not counted; "commit" is virtual memory only); lazy visible-only sample thumbnails (16-entry LRU) and avatars (160x160 cap, 16-entry LRU); 64x64 title-bar logo; precomputed library card keys/tooltips, off-screen card paint skipping, zero-clone backdrop/profile rendering; updated version metadata to 1.2.7.

**Shipped in 1.2.6:** bounded LRU thumbnail cache in Studio with downscaled 640×360 thumbnails, visible-only loading and immediate texture cleanup on eviction/delete (fixes RAM climbing and jumping with large libraries); separate selected-video backdrop texture and online sample thumbnail cache; lower player memory (16 KB read buffer, stack header read, reused IPC buffers, cached executable path, lazy frame buffer); updated executable version metadata to 1.2.6.

**Shipped in 1.2.5:** frame-exact pause/resume with an integer rational playhead (zero drift, no repeated/skipped frame); event-driven pause via WinEvent hooks + power broadcast; friendly `0xC00D5212` codec message; Studio OpenGL init logging (`studio.log`) + error message box; self-healing autostart registry entry; Linux AppImage rebuilt on Ubuntu 22.04 (glibc 2.35) so it starts on older distributions, with the AppImage filename derived from the workspace version, bundled XKB libraries for X11 startup, and a CI check that no bundled binary or library requires glibc newer than 2.35.

**Shipped in 1.2.3:** 3D quick-switcher overlay (`rwp-switcher`) with global hotkeys (`Ctrl+Alt+Right` / `Ctrl+Alt+Left` by default); smoother carousel rendering (cached text masks, scanline trapezoid clipping, dirty-row clearing, center-first thumbnail loading); customizable Studio background and text colors.

**Shipped in 1.2.2:** 120 FPS and 240 FPS options for conversion and playback; automatic Windows Efficiency mode (EcoQoS) when idle, paused, or at ≤ 60 FPS (disabled at 120 / 240 FPS); 32 KB read buffer, chunked index loading, stack-only window class check, `HeapCompact` trimming after the first loop and whenever private working set is ≥ 5 MB; updated exe version metadata.

**Shipped in 1.2.1:** fixed horizontal overflow in the Samples tab so video cards wrap cleanly into responsive rows based on window width.

**Shipped in 1.2.0** (includes unreleased 1.0.3 work): new logo, custom title bar, glass style, water backdrop and empty-library greeting, adaptive layout for small windows; GitHub sign-in and community samples (profiles, display names, likes, download counts); optional multi-monitor wallpaper sync; in-app updates with SHA-256 verification; H.264 fallback when H.265 conversion fails on long-term references.

**In 1.0.2:** a second display path for PCs where applying failed with `CreateDecodeSwapChain` (0x80070057), not yet confirmed on the affected hardware; videos with a different aspect ratio can now be added; long file names are handled; the Visual C++ Redistributable is no longer required.

**Shipped in 1.0.1:** fixed videos with spaces or special characters in the file path; the cache folder is now created automatically (fixes an error on fresh installs).

**Shipped in 1.0.0:** video-to-wallpaper conversion (H.264/H.265, multiple resolution presets), adjustable playback frame rate, library management (switch/delete/delete-all), live RAM/frame readout, English/Vietnamese UI, no-admin-required installer.

**Planned for later versions:** digitally signed installers (SignPath Foundation application submitted), desktop widgets (clock and similar small overlays), weather display, now-playing music info, and a community-contributed skin library.

## License

Sky Wallpaper is released under the [MIT License](LICENSE).

Copyright (c) 2026 HordSky

### Credits and third-party software

Sky Wallpaper is built with these open-source libraries. Thanks to their authors:

- [windows-rs](https://github.com/microsoft/windows-rs) by Microsoft (MIT / Apache-2.0): Win32, Direct3D and Media Foundation bindings.
- [egui / eframe](https://github.com/emilk/egui) by Emil Ernerfeldt (MIT / Apache-2.0): the Studio interface.
- [image](https://github.com/image-rs/image) (MIT / Apache-2.0): image decoding.
- [rayon](https://github.com/rayon-rs/rayon) (MIT / Apache-2.0): parallel processing.
- [rfd](https://github.com/PolyMeilex/rfd) (MIT): native file dialogs.
- [serde](https://github.com/serde-rs/serde) and [serde_json](https://github.com/serde-rs/json) (MIT / Apache-2.0): settings and data formats.
- [NSIS](https://nsis.sourceforge.io/) (zlib/libpng license): installer.
- [window-vibrancy](https://github.com/tauri-apps/window-vibrancy) (MIT / Apache-2.0): window effects.
- [Great Vibes](https://github.com/googlefonts/great-vibes) font (SIL Open Font License 1.1).
- Default backdrop photo by Kalden Harz on [Pexels](https://www.pexels.com/).

