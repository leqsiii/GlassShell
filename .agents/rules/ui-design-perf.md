---
trigger: always_on
description: UI/UX design philosophy, animation smoothness, Per-Monitor DPI, multi-monitor, and low-resource performance rules for GlassShell.
---

# GlassShell — UI/UX Design & Performance Rules

## 1. Visual Philosophy & Design System Discipline
- **Target aesthetic**: Windows 11 + macOS hybrid leaning clearly toward **macOS** — deep liquid glass, thin top specular borders, soft elevation shadows, spring motion, refined spacing, and optical alignment. Primary visual focus is **Windows 11 23H2/24H2+** (`RoundedBlurBackdrop` / Mica) with a clean **Windows 10 (1809+)** fallback (proper rounded-corner clipping).
- **Single source of truth**: All surfaces, typography, spacing, corner radii, borders, and accent colors MUST come from `glass_gfx::DesignTokens` (`theme.rs`) and `glass_gfx::MotionTokens` (`motion.rs`). Do not hardcode ad-hoc RGBA literals outside `theme.rs`.
- **Interaction craft & Settings Center priority**: Settings Center must reach flagship visual quality; every button, toggle, slider, flyout, and context menu must have crisp native feedback with zero stuck hover states and zero dead clicks.
- **Translucent glass clarity**: Maintain crisp layered glass contrast across Dark/Light modes, adaptive TopBar palettes, and `blur_enabled = false` / `reduced_effects` fallbacks. Every foreground/accent text pair must meet WCAG AA (`contrasting_text_on`).
- **Phase 3 Visual Polish Backlog**:
  - Soften the TopBar keyboard layout pill (`RU`) contrast to blend with glass, and eliminate the artifact line near the right edge of the TopBar.
  - Raise contrast on the disabled brightness slider in Control Center and the Launchpad search input.
  - Add layered glass depth and subtle specular highlight rims to Control Center cards, Dock, and DWM window previews.
  - Upgrade Launchpad fallback app icons.
- **External Design Skills Rule**: Do NOT activate `.agents/skills/` (`emil-design-eng`, `apple-design`, `impeccable`) in Phases 0–2. In Phase 3, apply their principles (spring physics, contrast, spacing, hierarchy, light/specular craft, interaction feel) strictly translated to **Rust + Direct3D 11 + Direct2D + DirectComposition** — never propose CSS/Web solutions.
- **Live OS theme sync**: System theme changes (`WM_SETTINGCHANGE`) must propagate live to Dock, TopBar, and open surfaces without mutating `config` before computing `ConfigChangeSet`.
- **Full i18n (25 languages) & RTL**: Never hardcode UI strings in English or partial En/Ru/Uk matches; route every user-visible label through `lang.t("key")` and verify key existence via tests. Every layout (Spotlight, Popover, Confirm Dialog, About, Settings rows, Flyouts, Toast) must mirror geometry and text alignment when `lang.is_rtl()`.
- **Keyboard & Focus Accessibility**: Interactive controls, tabs, and popovers must support `Tab`/arrow/`Enter`/`Esc`, keep focus order aligned with visual order, match focus-ring rects to click hitboxes, and handle `WM_MOUSELEAVE` so hover states never stick.

## 2. Animation Smoothness & Frame Pacing (60–360 Hz)
- Drive continuous animations through `glass_core::Spring` and `glass_gfx::MotionTokens` with frame-rate-independent `dt` (consistent clamp `0.0005..=0.05 s`) and VSync presentation via `end_frame_immediate()` + `DwmFlush()`.
- **DWM fallback**: Always check `DwmFlush()` return status; if DWM is unavailable (RDP, session lock, headless), sleep ~16 ms instead of busy-spinning at 100% CPU.
- **Reduced Motion**: When `!animations.enabled`, `reduced_motion`, or OS Reduced Motion is active, snap springs, slides, and shakes immediately in 0 extra frames.
- **No double-render per tick**: Mark state dirty inside `WndProc` and render once in the frame step rather than rendering once in `WndProc` and again in `step_frame()`.
- **Glass backdrop synchronization**: Prefer single-HWND `RoundedBlurBackdrop` on Windows 11 (eliminating companion-window lag and square-corner bleed). When using a companion `GlassBackdropWindow` (Win10 fallback), batch geometry updates with `BeginDeferWindowPos`/`DeferWindowPos`/`EndDeferWindowPos`, respect `blur_enabled = false`, and clip rounded corners properly on Win10 where `DWMWCP_ROUND` is ignored.

## 3. Per-Monitor DPI & Multi-Monitor Correctness
- The process runs `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`. Never assume 96 DPI or primary-monitor coordinates `(0, 0)..(SM_CXSCREEN, SM_CYSCREEN)`.
- **Monitor resolution**: Always resolve the target monitor via `MonitorFromWindow` / `MonitorFromPoint` + `GetMonitorInfoW` (for `rcMonitor` / `rcWork`, supporting negative coordinates) and `GetDpiForMonitor` — never `GetSystemMetrics(SM_CXSCREEN/SM_CYSCREEN)` or `SPI_GETWORKAREA` for overlays, popovers, confirm dialogs, Spotlight, Launchpad, DWM previews, Color Picker, Screen Ruler, FancyZones, or Settings.
- **Anchor on active/clicked monitor**: Primary monitor is the default focus, while utilities, flyouts, Spotlight, Launchpad, PowerTools, and Settings MUST open on the active/clicked monitor using its DPI and clamp BOTH horizontal (`left..right`) and vertical (`top..bottom`) bounds to its work area.
- **Configurable monitor placement**: Provide explicit Settings options for Dock and TopBar monitor target (primary monitor / specific monitor / all monitors).
- **Handle `WM_DPICHANGED` properly**: Every persistent or draggable window (Dock, TopBar, Settings, About, Flyouts) MUST read the new DPI from `HIWORD(wparam)`, reposition/resize using the suggested `*const RECT` in `lparam`, resize `GfxSurface` with the new DPI, and update cached DIP metrics.
- **No unscaled physical pixel constants**: Convert all margins, gaps, and min-widths from DIPs via `dpi / 96.0`; measure text width/wrapping via DirectWrite rather than fixed character-width multipliers.

## 4. Zero-Idle CPU, Minimal GPU & Bounded RAM
- **True kernel sleep in idle**: Avoid permanent polling timers (`750 ms` Dock watchdog, `900 ms` SMTC poll, `2.5 s` mic poll, `12 ms` media-banner equalizer timer). Prefer event-driven Win32/WinRT notifications (`SessionsChanged`, `PlaybackInfoChanged`, `SetWinEventHook` with per-event throttles) and stop all timers/animations as soon as springs settle.
- **Zero per-frame GPU/COM allocation**:
  - Never call `IDWriteFactory::CreateTextFormat`, `ID2D1Factory::CreateStrokeStyle`, `ID2D1DeviceContext::CreateSolidColorBrush`, or `CreatePathGeometry` in hot render loops (`icons_vec.rs`, `bar.rs`, `flyouts.rs`, `control_center.rs`, `settings_ui`, `spotlight`, `launchpad`). Cache text formats, stroke styles, and static geometries in `SharedGfxContext` / surface caches, and always use `surface.get_or_create_brush`.
  - During opacity/fade animations, modulate `ID2D1Brush::SetOpacity` (or a D2D opacity layer) instead of inserting new alpha-keyed colors into `SurfaceBrushCache` / `SurfaceGradientCache` every frame.
  - Only repaint on `WM_MOUSEMOVE` when the hovered hit-target, slider value, or active animation state actually changes.
- **Never block the UI thread**:
  - Keep icon extraction (`IShellItemImageFactory`/`WM_GETICON`), `get_system_specs()`, disk cache hydration (`apps_index`), DDC/CI & WMI brightness, `powercfg`/PowerShell probes, Bluetooth/Wi-Fi scans, and `BitBlt` color sampling off the UI thread.
  - Coalesce rapid async requests (sliders, media seek, weather search) onto a single serialized worker with a generation/latest-value slot — never spawn a new OS thread per drag event or click.
- **Memory & power discipline**:
  - Transient overlays (Spotlight, Launchpad, Toast, Media Banner, Tray Tooltip, Flyouts) must release their `GfxSurface` and call `glass_gfx::trim_gpu_memory()` when hidden.
  - Target **40–60 MB RAM** and **0% CPU** at idle, with a hard ceiling of **<= 100 MB RAM**; respect `PerformanceProfile` (`LowResource` / `Balanced` / `HighQuality`), `MemoryBudget`, and Battery Saver (`reduce_effects_on_battery_saver`).
  - Keep disabled PowerTools at strictly 0% CPU/GPU/hook overhead.
