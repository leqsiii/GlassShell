# Third-Party Notices (GlassShell)

This file lists third-party permissive projects whose design patterns or algorithms were adapted (reimplemented cleanly in safe Rust for `windows = "0.58"`) into GlassShell.

> Note: `DwmGetCompositionTimingInfo` refresh-interval fallback in `crates/gfx/src/surface.rs` was implemented cleanly from scratch against official Win32 documentation; no Apache-2.0 code from `gpui-pre-windows` / Zed is included.

1. **glint** (MIT License) — *motion timing constants (`HOVER_IN`, `HOVER_OUT`, `RECEDE`, `LIFT`) and `enter`/`glide` cubic-bezier parameters (`crates/gfx/src/motion.rs`), Precision Touchpad `Windows.Devices.Haptics` (`VibrationDevice` / `SimpleHapticsController`) lazy MTA worker pattern (`crates/win_shell/src/haptics.rs`), and offline `Windows.Media.Ocr` engine probe pattern (`crates/win_shell/src/ocr.rs`, adapted to `windows = "0.58"` `.get()` + `CoIncrementMTAUsage`)*
   - Source: https://github.com/shadijhade/glint (commit `5a1bf17`)
   - Copyright (c) 2025-2026 Shadi Sadi
   - Licensed under the MIT License.

2. **ASCII-wall** (MIT License) — *Win32 EcoQoS (`PROCESS_POWER_THROTTLING_EXECUTION_SPEED`), `WTSRegisterSessionNotification`, `GUID_CONSOLE_DISPLAY_STATE` / `GUID_ACDC_POWER_SOURCE` power-pause pattern (`crates/win_shell/src/system_ops.rs`, `crates/app/src/main.rs`), plus Win11 24H2 `1×1` layered desktop-attachment sequence and Z-order desktop-occlusion walk (`crates/win_shell/src/windows_tracker.rs`, `crates/widgets/src/manager.rs`)*
   - Source: https://github.com/Vovanosa/ASCII-wall (commit `97abe68`)
   - Copyright (c) 2026 AsciiWall contributors
   - Licensed under the MIT License.

3. **CenterStage** (MIT License) — *pre-extraction UNC/device/reparse-point `CreateFileW` + `GetFileInformationByHandleEx` guard pattern (refined with tag-aware local allowances for WindowsApps/WOF/hydrated OneDrive/Scoop) in `crates/win_shell/src/icons.rs`, plus `NativeWindowPlacement` verified async window-move loop (`SendMessageTimeoutW(WM_NULL)`, `(PID, TID)` anti-recycling guard, `SWP_ASYNCWINDOWPOS` + `GetWindowRect` 1 px confirmation, UIPI `ERROR_ACCESS_DENIED` skip) and `WindowDetectionService` strict eligibility filter (`crates/win_shell/src/spaces_win.rs`, `crates/powertools/src/{window_tools,grab_move}.rs`)*
   - Source: https://github.com/samonjoat/CenterStage (commit `90b5477`)
   - Copyright (c) 2026 Samon Joat
   - Licensed under the MIT License.

4. **OurWallpaper** (MIT License) — *outbound host and non-public IP egress validation pattern (`crates/win_shell/src/net_guard.rs`), plus `AutoPauseDebouncer` / `PauseStateMachine` / per-monitor occlusion & `can_release_vram` logic and 3-mode Win11 24H2+ Raised Desktop host discovery + external `SWP_HIDEWINDOW` guard (reimplemented safely with `catch_unwind` on all `extern "system"` callbacks and mockable probes in `crates/win_shell/src/windows_tracker.rs` and `crates/widgets/src/manager.rs`)*
   - Source: https://github.com/itsALONE/OurWallpaper (commit `d2cc023`)
   - Copyright (c) 2026 itsALONE
   - Licensed under the MIT License.

5. **PearUI** (MIT License) — *event-driven webcam monitoring via Media Foundation `IMFSensorActivityMonitor` (`crates/win_shell/src/microphone.rs`), lightweight `GameDetector` path/launcher heuristics (`crates/win_shell/src/windows_tracker.rs`), DPAPI clipboard history (`CryptProtectData`/`CryptUnprotectData`), `ClipExclusion` privacy format filtering (`ExcludeClipboardContentFromMonitorProcessing` / `CanIncludeInClipboardHistory`), and bounded `ClipImageStore` (`crates/win_shell/src/clipboard.rs`), plus optional Explorer/Desktop `QuickLook` (`Space`) preview concept (`crates/powertools/src/quick_look.rs`) — all reimplemented safely from scratch in Rust with `catch_unwind`, lock-free `PostMessageW`, RAII handle/buffer cleanup, `write_volatile` plaintext zeroization, and zero DLL injection*
   - Source: https://github.com/guruswarupa/PearUI (commit `a160925`)
   - Copyright (c) 2026 Guru Swarupa
   - Licensed under the MIT License.

6. **AudioFork** (MIT License) — *`Windows.Media.Internal.AudioPolicyConfig` IIDs (`Win10` / `Win11 21H2+`), `SWD#MMDEVAPI` PnP device-ID format, and `msedgewebview2.exe` parent-process walk concept in `crates/win_shell/src/audio_mixer.rs`, reimplemented safely from scratch with `OnceLock` System32 `combase.dll` loading, `ComApartmentGuard` (preserving COM refcount and drop order), RAII `HStringGuard`/`AudioPolicyFactoryGuard`, OS-build guard (`>= 17763`), null-checked vtable slots, cycle-safe depth-16 `CreateToolhelp32Snapshot` traversal, and graceful error fallback*
   - Source: https://github.com/VimukthiPramudantha/AudioFork (commit `e5a3344`)
   - Copyright (c) 2026 Vimukthi pramudantha
   - Licensed under the MIT License.

7. **ProtonSearch** (MIT License) — *clipboard `GlobalSize`-bounded reading & DIB/PNG checked dimension validation (`crates/win_shell/src/clipboard.rs`), offline `Windows.Media.Ocr` `SoftwareBitmap` recognition workflow (`crates/win_shell/src/ocr.rs`), and bounded `MAX_CONCURRENT_PREVIEWS = 2` / `<= 512 KB` preview concurrency design (`crates/powertools/src/quick_look.rs`), reimplemented safely in Rust for `windows = "0.58"`*
   - Source: https://github.com/PranshulSoni/protonsearch (commit `a43bde8`)
   - Copyright (c) 2026 Pranshul Soni
   - Licensed under the MIT License.
