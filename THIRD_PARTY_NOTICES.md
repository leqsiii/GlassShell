# Third-Party Notices (GlassShell)

This file lists third-party permissive projects whose design patterns or algorithms were adapted (reimplemented cleanly in safe Rust for `windows = "0.58"`) into GlassShell.

> Note: `DwmGetCompositionTimingInfo` refresh-interval fallback in `crates/gfx/src/surface.rs` was implemented cleanly from scratch against official Win32 documentation; no Apache-2.0 code from `gpui-pre-windows` / Zed is included.

1. **glint** (MIT License) — *motion timing constants (`HOVER_IN`, `HOVER_OUT`, `RECEDE`, `LIFT`) and `enter`/`glide` cubic-bezier parameters in `crates/gfx/src/motion.rs`*
   - Source: https://github.com/shadijhade/glint (commit `5a1bf17`)
   - Copyright (c) 2025-2026 Shadi Sadi
   - Licensed under the MIT License.

2. **ASCII-wall** (MIT License) — *Win32 EcoQoS (`PROCESS_POWER_THROTTLING_EXECUTION_SPEED`), `WTSRegisterSessionNotification`, `GUID_CONSOLE_DISPLAY_STATE` / `GUID_ACDC_POWER_SOURCE` power-pause pattern (`crates/win_shell/src/system_ops.rs`, `crates/app/src/main.rs`), plus Win11 24H2 `1×1` layered desktop-attachment sequence and Z-order desktop-occlusion walk (`crates/win_shell/src/windows_tracker.rs`, `crates/widgets/src/manager.rs`)*
   - Source: https://github.com/Vovanosa/ASCII-wall (commit `97abe68`)
   - Copyright (c) 2026 AsciiWall contributors
   - Licensed under the MIT License.

3. **CenterStage** (MIT License) — *pre-extraction UNC/device/reparse-point `CreateFileW` + `GetFileInformationByHandleEx` guard pattern (refined with tag-aware local allowances for WindowsApps/WOF/hydrated OneDrive/Scoop) in `crates/win_shell/src/icons.rs`*
   - Source: https://github.com/samonjoat/CenterStage (commit `90b5477`)
   - Copyright (c) 2026 Samon Joat
   - Licensed under the MIT License.

4. **OurWallpaper** (MIT License) — *outbound host and non-public IP egress validation pattern (`crates/win_shell/src/net_guard.rs`), plus `AutoPauseDebouncer` / `PauseStateMachine` / per-monitor occlusion & `can_release_vram` logic and 3-mode Win11 24H2+ Raised Desktop host discovery + external `SWP_HIDEWINDOW` guard (reimplemented safely with `catch_unwind` on all `extern "system"` callbacks and mockable probes in `crates/win_shell/src/windows_tracker.rs` and `crates/widgets/src/manager.rs`)*
   - Source: https://github.com/itsALONE/OurWallpaper (commit `d2cc023`)
   - Copyright (c) 2026 itsALONE
   - Licensed under the MIT License.

5. **PearUI** (MIT License) — *event-driven webcam monitoring via Media Foundation `IMFSensorActivityMonitor` (`crates/win_shell/src/microphone.rs`) and lightweight `GameDetector` path/launcher heuristics (`crates/win_shell/src/windows_tracker.rs`), reimplemented safely from scratch in Rust with `#[implement]` + `catch_unwind`, lock-free `PostMessageW`, System32-restricted dynamic DLL loading, RAII `Stop()`/`Drop`, ConsentStore fallback, and bounded per-PID caching (zero DLL injection)*
   - Source: https://github.com/guruswarupa/PearUI (commit `a160925`)
   - Copyright (c) 2026 Guru Swarupa
   - Licensed under the MIT License.

6. **AudioFork** (MIT License) — *`Windows.Media.Internal.AudioPolicyConfig` IIDs (`Win10` / `Win11 21H2+`), `SWD#MMDEVAPI` PnP device-ID format, and `msedgewebview2.exe` parent-process walk concept in `crates/win_shell/src/audio_mixer.rs`, reimplemented safely from scratch with `OnceLock` System32 `combase.dll` loading, `ComApartmentGuard` (preserving COM refcount and drop order), RAII `HStringGuard`/`AudioPolicyFactoryGuard`, OS-build guard (`>= 17763`), null-checked vtable slots, cycle-safe depth-16 `CreateToolhelp32Snapshot` traversal, and graceful error fallback*
   - Source: https://github.com/VimukthiPramudantha/AudioFork (commit `e5a3344`)
   - Copyright (c) 2026 Vimukthi pramudantha
   - Licensed under the MIT License.
