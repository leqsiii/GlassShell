use std::env;
use std::fs;
use std::path::PathBuf;

/// Generates the minimalist, recognizable GlassShell multi-resolution icon (16..256px)
/// plus standard Win32 `RT_VERSION` (`VS_VERSION_INFO`) and `RT_MANIFEST` resources, and embeds
/// them directly into `glass_shell.exe` with zero external tools (GNU + MSVC parity).
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=../../Cargo.toml");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let sizes: &[u32] = &[16, 24, 32, 48, 64, 128, 256];
    let mut dibs: Vec<(u32, Vec<u8>)> = Vec::with_capacity(sizes.len());
    for &sz in sizes {
        dibs.push((sz, render_icon_dib(sz)));
    }

    // Write standard .ico alongside build artifacts for inspection/packaging
    let ico_bytes = build_ico_file(&dibs);
    let _ = fs::write(out_dir.join("glassshell.ico"), &ico_bytes);

    let pkg_version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "1.0.0".into());
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "x86_64".into());
    let version_info = build_vs_version_info(&pkg_version);
    let manifest_xml = build_app_manifest(&pkg_version, &target_arch);

    // Emit a standard PE/COFF .o object containing the .rsrc section (works with both
    // x86_64-pc-windows-gnu ld AND x86_64-pc-windows-msvc link.exe with zero external tools).
    let obj_bytes = build_coff_rsrc_obj(&dibs, &version_info, &manifest_xml, &target_arch);
    let obj_path = out_dir.join("glassshell_icon.o");
    fs::write(&obj_path, &obj_bytes).expect("write glassshell_icon.o");

    println!("cargo:rustc-link-arg-bins={}", obj_path.display());
}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = clamp01((x - edge0) / (edge1 - edge0));
    t * t * (3.0 - 2.0 * t)
}

/// Signed distance to a rounded box centered at `(cx, cy)` with half-extents `(hx, hy)` and corner radius `r`.
fn sd_rounded_box(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let dx = (px - cx).abs() - (hx - r);
    let dy = (py - cy).abs() - (hy - r);
    let out_d = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
    let in_d = dx.max(dy).min(0.0);
    out_d + in_d - r
}

/// Alpha-composites straight RGBA `src` over straight RGBA `dst`.
fn over(dst: [f32; 4], src: [f32; 4]) -> [f32; 4] {
    let sa = clamp01(src[3]);
    let da = clamp01(dst[3]);
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-6 {
        return [0.0; 4];
    }
    let inv = 1.0 / out_a;
    [
        (src[0] * sa + dst[0] * da * (1.0 - sa)) * inv,
        (src[1] * sa + dst[1] * da * (1.0 - sa)) * inv,
        (src[2] * sa + dst[2] * da * (1.0 - sa)) * inv,
        out_a,
    ]
}

/// Samples the minimalist GlassShell emblem at normalized coordinates `(u, v)` in `[-1, 1]`.
/// Motif: sleek deep-slate frosted glass squircle + subtle top specular rim + crisp layered
/// translucent glass window panes (recognizably "GlassShell", zero clutter, sharp at 16px..256px).
fn sample_glassshell_icon(u: f32, v: f32, aa: f32) -> [f32; 4] {
    let mut col = [0.0_f32; 4];

    // 1. Outer squircle base (deep refined sapphire-obsidian glass gradient)
    let d_outer = sd_rounded_box(u, v, 0.0, 0.0, 0.88, 0.88, 0.28);
    let outer_cov = 1.0 - smoothstep(-aa, aa, d_outer);
    if outer_cov > 0.001 {
        let t_diag = clamp01((u * 0.45 + v * 0.75 + 0.85) * 0.55);
        // Subtle modern cool obsidian -> deep ocean glass gradient
        let r = 0.07 + 0.05 * (1.0 - t_diag) + 0.02 * t_diag;
        let g = 0.14 + 0.17 * (1.0 - t_diag) + 0.05 * t_diag;
        let b = 0.26 + 0.30 * (1.0 - t_diag) + 0.14 * t_diag;

        // Soft upper-left internal glass glow
        let glow_d = ((u + 0.32).powi(2) + (v + 0.38).powi(2)).sqrt();
        let glow = (1.0 - smoothstep(0.0, 1.05, glow_d)) * 0.28;
        let base = [
            clamp01(r + glow * 0.38),
            clamp01(g + glow * 0.72),
            clamp01(b + glow * 1.00),
            outer_cov,
        ];
        col = over(col, base);

        // Crisp translucent outer glass rim highlight
        let rim = (1.0 - smoothstep(0.0, 0.055 + aa, d_outer.abs())) * outer_cov;
        if rim > 0.001 {
            let top_bias = clamp01((-v * 0.65 - u * 0.25) * 0.65 + 0.55);
            let rim_a = rim * (0.20 + 0.42 * top_bias);
            col = over(col, [0.80, 0.93, 1.0, rim_a]);
        }
    }

    // 2. Back glass pane (upper-left shifted translucent frosted layer)
    let d_back = sd_rounded_box(u, v, -0.11, -0.11, 0.37, 0.37, 0.13);
    let back_cov = 1.0 - smoothstep(-aa, aa, d_back);
    if back_cov > 0.001 {
        let back_t = clamp01((u + v + 0.9) * 0.5);
        let back_col = [
            0.30 + 0.16 * (1.0 - back_t),
            0.72 + 0.14 * (1.0 - back_t),
            0.98,
            0.40 * back_cov,
        ];
        col = over(col, back_col);
        let b_rim = (1.0 - smoothstep(0.0, 0.042 + aa, d_back.abs())) * back_cov;
        if b_rim > 0.001 {
            col = over(col, [0.92, 0.98, 1.0, b_rim * 0.55]);
        }
    }

    // 3. Front elevated glass pane (lower-right shifted crisp frosted white-ice layer)
    let d_front = sd_rounded_box(u, v, 0.12, 0.12, 0.37, 0.37, 0.13);
    // Subtle drop shadow of front pane onto back pane
    let d_shadow = sd_rounded_box(u, v, 0.10, 0.15, 0.37, 0.37, 0.13);
    let shadow_cov = (1.0 - smoothstep(-0.02, 0.10, d_shadow)) * outer_cov;
    if shadow_cov > 0.001 {
        col = over(col, [0.02, 0.05, 0.12, shadow_cov * 0.30]);
    }

    let front_cov = 1.0 - smoothstep(-aa, aa, d_front);
    if front_cov > 0.001 {
        let ft = clamp01(((u - 0.12) + (v - 0.12) + 0.65) * 0.68);
        let front_col = [
            0.94 - 0.14 * ft,
            0.98 - 0.08 * ft,
            1.00 - 0.02 * ft,
            0.90 * front_cov,
        ];
        col = over(col, front_col);

        // Specular diagonal glass sheen across front pane
        let sheen = 1.0 - smoothstep(0.0, 0.24, ((u - 0.02) + (v - 0.02)).abs());
        if sheen > 0.001 {
            col = over(col, [1.0, 1.0, 1.0, sheen * 0.24 * front_cov]);
        }

        // Crisp border around front pane
        let f_rim = (1.0 - smoothstep(0.0, 0.036 + aa, d_front.abs())) * front_cov;
        if f_rim > 0.001 {
            col = over(col, [1.0, 1.0, 1.0, f_rim * 0.72]);
        }
    }

    // 4. Minimalist dock pill indicator at the bottom of the squircle (subtle signature of GlassShell)
    let d_dock = sd_rounded_box(u, v, 0.0, 0.66, 0.28, 0.048, 0.046);
    let dock_cov = 1.0 - smoothstep(-aa, aa, d_dock);
    if dock_cov > 0.001 {
        col = over(col, [0.82, 0.94, 1.0, 0.78 * dock_cov]);
    }

    col
}

/// Renders a 32-bit BGRA Win32 DIB (40-byte BITMAPINFOHEADER + bottom-up BGRA + 1bpp AND mask).
fn render_icon_dib(size: u32) -> Vec<u8> {
    let w = size as usize;
    let h = size as usize;
    let ss = if size <= 32 { 4 } else { 2 };
    let aa = (1.4 / size as f32).max(0.008);

    let mut rgba = vec![[0u8; 4]; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0.0_f32; 4];
            for sy in 0..ss {
                for sx in 0..ss {
                    let fx = (x as f32 + (sx as f32 + 0.5) / ss as f32) / w as f32;
                    let fy = (y as f32 + (sy as f32 + 0.5) / ss as f32) / h as f32;
                    let u = fx * 2.0 - 1.0;
                    let v = fy * 2.0 - 1.0;
                    let s = sample_glassshell_icon(u, v, aa);
                    // Accumulate premultiplied for accurate supersampling
                    acc[0] += s[0] * s[3];
                    acc[1] += s[1] * s[3];
                    acc[2] += s[2] * s[3];
                    acc[3] += s[3];
                }
            }
            let n = (ss * ss) as f32;
            let a = (acc[3] / n).clamp(0.0, 1.0);
            let (r, g, b) = if a > 1e-5 {
                (
                    (acc[0] / acc[3]).clamp(0.0, 1.0),
                    (acc[1] / acc[3]).clamp(0.0, 1.0),
                    (acc[2] / acc[3]).clamp(0.0, 1.0),
                )
            } else {
                (0.0, 0.0, 0.0)
            };
            rgba[y * w + x] = [
                (b * 255.0).round() as u8,
                (g * 255.0).round() as u8,
                (r * 255.0).round() as u8,
                (a * 255.0).round() as u8,
            ];
        }
    }

    let and_stride = w.div_ceil(32) * 4;
    let pixel_bytes = w * h * 4;
    let mask_bytes = and_stride * h;
    let mut dib = Vec::with_capacity(40 + pixel_bytes + mask_bytes);

    // BITMAPINFOHEADER (biHeight = 2 * h per ICO/RT_ICON specification)
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&(size as i32).to_le_bytes());
    dib.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes()); // planes
    dib.extend_from_slice(&32u16.to_le_bytes()); // bpp
    dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    dib.extend_from_slice(&((pixel_bytes + mask_bytes) as u32).to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());

    // Bottom-up 32-bit BGRA XOR bitmap
    for y in (0..h).rev() {
        for x in 0..w {
            dib.extend_from_slice(&rgba[y * w + x]);
        }
    }

    // Bottom-up 1bpp AND mask (bit=1 where alpha==0)
    for y in (0..h).rev() {
        let mut row = vec![0u8; and_stride];
        for x in 0..w {
            if rgba[y * w + x][3] < 16 {
                row[x / 8] |= 0x80 >> (x % 8);
            }
        }
        dib.extend_from_slice(&row);
    }

    dib
}

fn build_ico_file(dibs: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let count = dibs.len() as u16;
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // ICO
    out.extend_from_slice(&count.to_le_bytes());

    let mut offset = 6u32 + (dibs.len() as u32) * 16;
    for &(sz, ref dib) in dibs {
        let b = if sz >= 256 { 0u8 } else { sz as u8 };
        out.push(b);
        out.push(b);
        out.push(0); // color count
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bpp
        out.extend_from_slice(&(dib.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += dib.len() as u32;
    }
    for (_, dib) in dibs {
        out.extend_from_slice(dib);
    }
    out
}

fn push_dir_header(buf: &mut Vec<u8>, id_entries: u16) {
    buf.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    buf.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    buf.extend_from_slice(&0u16.to_le_bytes()); // MajorVersion
    buf.extend_from_slice(&0u16.to_le_bytes()); // MinorVersion
    buf.extend_from_slice(&0u16.to_le_bytes()); // NumberOfNamedEntries
    buf.extend_from_slice(&id_entries.to_le_bytes()); // NumberOfIdEntries
}

fn push_dir_entry(buf: &mut Vec<u8>, id: u32, offset: u32, is_subdir: bool) {
    buf.extend_from_slice(&id.to_le_bytes());
    let val = if is_subdir {
        offset | 0x8000_0000
    } else {
        offset
    };
    buf.extend_from_slice(&val.to_le_bytes());
}

fn parse_version_quad(version: &str) -> (u16, u16, u16, u16) {
    let base = version.split('-').next().unwrap_or(version);
    let mut parts = base.split('.').filter_map(|p| p.parse::<u16>().ok());
    (
        parts.next().unwrap_or(1),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

fn push_utf16_nul(buf: &mut Vec<u8>, s: &str) {
    for unit in s.encode_utf16().chain(std::iter::once(0)) {
        buf.extend_from_slice(&unit.to_le_bytes());
    }
}

fn pad4(buf: &mut Vec<u8>) {
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
}

fn patch_u16_le(buf: &mut [u8], offset: usize, value: u16) {
    let bytes = value.to_le_bytes();
    buf[offset] = bytes[0];
    buf[offset + 1] = bytes[1];
}

/// Builds a spec-compliant Win32 `VS_VERSIONINFO` (`RT_VERSION` #1) binary payload
/// using the workspace version from `Cargo.toml`.
fn build_vs_version_info(version: &str) -> Vec<u8> {
    let (maj, min, pat, bld) = parse_version_quad(version);
    let file_ver_str = format!("{maj}.{min}.{pat}.{bld}");
    let mut buf = Vec::with_capacity(1024);

    // VS_VERSIONINFO header
    let root_start = buf.len();
    buf.extend_from_slice(&0u16.to_le_bytes()); // wLength (patched below)
    buf.extend_from_slice(&52u16.to_le_bytes()); // wValueLength (sizeof VS_FIXEDFILEINFO)
    buf.extend_from_slice(&0u16.to_le_bytes()); // wType = binary
    push_utf16_nul(&mut buf, "VS_VERSION_INFO");
    pad4(&mut buf);

    // VS_FIXEDFILEINFO (52 bytes)
    let file_ms = ((maj as u32) << 16) | (min as u32);
    let file_ls = ((pat as u32) << 16) | (bld as u32);
    buf.extend_from_slice(&0xFEEF_04BDu32.to_le_bytes()); // dwSignature
    buf.extend_from_slice(&0x0001_0000u32.to_le_bytes()); // dwStrucVersion
    buf.extend_from_slice(&file_ms.to_le_bytes()); // dwFileVersionMS
    buf.extend_from_slice(&file_ls.to_le_bytes()); // dwFileVersionLS
    buf.extend_from_slice(&file_ms.to_le_bytes()); // dwProductVersionMS
    buf.extend_from_slice(&file_ls.to_le_bytes()); // dwProductVersionLS
    buf.extend_from_slice(&0x0000_003Fu32.to_le_bytes()); // dwFileFlagsMask (VS_FFI_FILEFLAGSMASK)
    buf.extend_from_slice(&0u32.to_le_bytes()); // dwFileFlags
    buf.extend_from_slice(&0x0004_0004u32.to_le_bytes()); // dwFileOS (VOS_NT_WINDOWS32)
    buf.extend_from_slice(&0x0000_0001u32.to_le_bytes()); // dwFileType (VFT_APP)
    buf.extend_from_slice(&0u32.to_le_bytes()); // dwFileSubtype
    buf.extend_from_slice(&0u32.to_le_bytes()); // dwFileDateMS
    buf.extend_from_slice(&0u32.to_le_bytes()); // dwFileDateLS
    pad4(&mut buf);

    // StringFileInfo
    let sfi_start = buf.len();
    buf.extend_from_slice(&0u16.to_le_bytes()); // wLength
    buf.extend_from_slice(&0u16.to_le_bytes()); // wValueLength
    buf.extend_from_slice(&1u16.to_le_bytes()); // wType = text
    push_utf16_nul(&mut buf, "StringFileInfo");
    pad4(&mut buf);

    // StringTable (040904B0 = en-US, Unicode UTF-16)
    let st_start = buf.len();
    buf.extend_from_slice(&0u16.to_le_bytes()); // wLength
    buf.extend_from_slice(&0u16.to_le_bytes()); // wValueLength
    buf.extend_from_slice(&1u16.to_le_bytes()); // wType = text
    push_utf16_nul(&mut buf, "040904B0");
    pad4(&mut buf);

    let entries: &[(&str, &str)] = &[
        ("CompanyName", "leqsiii"),
        ("FileDescription", "GlassShell Desktop Shell"),
        ("FileVersion", &file_ver_str),
        ("InternalName", "glass_shell"),
        ("LegalCopyright", "Copyright (c) 2026 leqsiii. MIT License."),
        ("OriginalFilename", "glass_shell.exe"),
        ("ProductName", "GlassShell"),
        ("ProductVersion", version),
        (
            "Comments",
            "Native portable Windows 10/11 desktop shell (https://github.com/leqsiii/GlassShell)",
        ),
    ];

    for (idx, &(k, v)) in entries.iter().enumerate() {
        let entry_start = buf.len();
        let val_u16_len = v.encode_utf16().count() + 1;
        buf.extend_from_slice(&0u16.to_le_bytes()); // wLength
        buf.extend_from_slice(&(val_u16_len as u16).to_le_bytes()); // wValueLength in WORDs
        buf.extend_from_slice(&1u16.to_le_bytes()); // wType = text
        push_utf16_nul(&mut buf, k);
        pad4(&mut buf);
        push_utf16_nul(&mut buf, v);
        let entry_len = (buf.len() - entry_start) as u16;
        patch_u16_le(&mut buf, entry_start, entry_len);
        if idx + 1 < entries.len() {
            pad4(&mut buf);
        }
    }

    let st_len = (buf.len() - st_start) as u16;
    patch_u16_le(&mut buf, st_start, st_len);
    let sfi_len = (buf.len() - sfi_start) as u16;
    patch_u16_le(&mut buf, sfi_start, sfi_len);
    pad4(&mut buf);

    // VarFileInfo
    let vfi_start = buf.len();
    buf.extend_from_slice(&0u16.to_le_bytes()); // wLength
    buf.extend_from_slice(&0u16.to_le_bytes()); // wValueLength
    buf.extend_from_slice(&1u16.to_le_bytes()); // wType = text
    push_utf16_nul(&mut buf, "VarFileInfo");
    pad4(&mut buf);

    let var_start = buf.len();
    buf.extend_from_slice(&0u16.to_le_bytes()); // wLength
    buf.extend_from_slice(&4u16.to_le_bytes()); // wValueLength (4 bytes)
    buf.extend_from_slice(&0u16.to_le_bytes()); // wType = binary
    push_utf16_nul(&mut buf, "Translation");
    pad4(&mut buf);
    buf.extend_from_slice(&0x0409u16.to_le_bytes()); // LANG_ENGLISH / SUBLANG_ENGLISH_US
    buf.extend_from_slice(&0x04B0u16.to_le_bytes()); // CP_UNICODE (1200)
    let var_len = (buf.len() - var_start) as u16;
    patch_u16_le(&mut buf, var_start, var_len);
    let vfi_len = (buf.len() - vfi_start) as u16;
    patch_u16_le(&mut buf, vfi_start, vfi_len);

    let root_len = (buf.len() - root_start) as u16;
    patch_u16_le(&mut buf, root_start, root_len);
    buf
}

/// Builds a standard Win32 application manifest (`RT_MANIFEST` #1) declaring `asInvoker`,
/// Windows 10/11 compatibility, PerMonitorV2 DPI awareness, and long-path support.
fn build_app_manifest(version: &str, target_arch: &str) -> Vec<u8> {
    let (maj, min, pat, bld) = parse_version_quad(version);
    let manifest_arch = match target_arch {
        "aarch64" => "arm64",
        "x86" => "x86",
        _ => "amd64",
    };
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity
    version="{maj}.{min}.{pat}.{bld}"
    processorArchitecture="{manifest_arch}"
    name="leqsiii.GlassShell"
    type="win32"/>
  <description>GlassShell native portable desktop shell for Windows 10 and 11</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
</assembly>
"#
    );
    xml.into_bytes()
}

/// Builds a spec-compliant PE/COFF object file (`.o`) containing a `.rsrc` section with
/// `RT_ICON` (#1..=#N), `RT_GROUP_ICON` (#1), `RT_VERSION` (#1), and `RT_MANIFEST` (#1),
/// compatible with both GNU `ld` and MSVC `link.exe`.
fn build_coff_rsrc_obj(
    dibs: &[(u32, Vec<u8>)],
    version_info: &[u8],
    manifest_xml: &[u8],
    target_arch: &str,
) -> Vec<u8> {
    let n = dibs.len();
    let total_leaves = n + 3; // n icons + group icon + version info + manifest

    // Build RT_GROUP_ICON (#1) payload
    let mut grp = Vec::with_capacity(6 + n * 14);
    grp.extend_from_slice(&0u16.to_le_bytes()); // reserved
    grp.extend_from_slice(&1u16.to_le_bytes()); // type = icon
    grp.extend_from_slice(&(n as u16).to_le_bytes());
    for (idx, &(sz, ref dib)) in dibs.iter().enumerate() {
        let b = if sz >= 256 { 0u8 } else { sz as u8 };
        grp.push(b);
        grp.push(b);
        grp.push(0);
        grp.push(0);
        grp.extend_from_slice(&1u16.to_le_bytes());
        grp.extend_from_slice(&32u16.to_le_bytes());
        grp.extend_from_slice(&(dib.len() as u32).to_le_bytes());
        grp.extend_from_slice(&((idx + 1) as u16).to_le_bytes());
    }

    // Calculate deterministic offsets inside `.rsrc`
    // Level 1 (Root): 16 + 4*8 = 48 bytes (sorted: Type 3, 14, 16, 24)
    let off_l2_icons = 48u32;
    let l2_icons_sz = 16u32 + (n as u32) * 8;
    let off_l2_group = off_l2_icons + l2_icons_sz;
    let l2_single_sz = 16u32 + 8;
    let off_l2_version = off_l2_group + l2_single_sz;
    let off_l2_manifest = off_l2_version + l2_single_sz;

    // Level 3 (Language dirs): total_leaves dirs, each 16 + 8 = 24 bytes
    let off_l3_base = off_l2_manifest + l2_single_sz;
    let l3_dir_sz = 24u32;
    let off_data_entries = off_l3_base + (total_leaves as u32 * l3_dir_sz);
    let data_entry_sz = 16u32;
    let off_raw_data_base = off_data_entries + (total_leaves as u32 * data_entry_sz);

    // Precompute raw payload offsets (4-byte aligned)
    let mut payloads: Vec<(&[u8], u32)> = Vec::with_capacity(total_leaves);
    for (_, dib) in dibs {
        payloads.push((dib.as_slice(), 0));
    }
    payloads.push((grp.as_slice(), 0));
    payloads.push((version_info, 0));
    payloads.push((manifest_xml, 65001)); // UTF-8

    let mut raw_offsets: Vec<u32> = Vec::with_capacity(total_leaves);
    let mut cur_raw = off_raw_data_base;
    for &(data, _) in &payloads {
        raw_offsets.push(cur_raw);
        cur_raw += ((data.len() as u32) + 3) & !3;
    }

    let mut rsrc = Vec::new();
    let mut reloc_vaddrs: Vec<u32> = Vec::with_capacity(total_leaves);

    // Level 1: Root directory (Types 3 = RT_ICON, 14 = RT_GROUP_ICON, 16 = RT_VERSION, 24 = RT_MANIFEST)
    push_dir_header(&mut rsrc, 4);
    push_dir_entry(&mut rsrc, 3, off_l2_icons, true);
    push_dir_entry(&mut rsrc, 14, off_l2_group, true);
    push_dir_entry(&mut rsrc, 16, off_l2_version, true);
    push_dir_entry(&mut rsrc, 24, off_l2_manifest, true);

    // Level 2: RT_ICON entries (IDs 1..=n)
    debug_assert_eq!(rsrc.len() as u32, off_l2_icons);
    push_dir_header(&mut rsrc, n as u16);
    for i in 0..n {
        push_dir_entry(
            &mut rsrc,
            (i + 1) as u32,
            off_l3_base + (i as u32) * l3_dir_sz,
            true,
        );
    }

    // Level 2: RT_GROUP_ICON entry (ID 1)
    debug_assert_eq!(rsrc.len() as u32, off_l2_group);
    push_dir_header(&mut rsrc, 1);
    push_dir_entry(&mut rsrc, 1, off_l3_base + (n as u32) * l3_dir_sz, true);

    // Level 2: RT_VERSION entry (ID 1)
    debug_assert_eq!(rsrc.len() as u32, off_l2_version);
    push_dir_header(&mut rsrc, 1);
    push_dir_entry(
        &mut rsrc,
        1,
        off_l3_base + ((n + 1) as u32) * l3_dir_sz,
        true,
    );

    // Level 2: RT_MANIFEST entry (ID 1)
    debug_assert_eq!(rsrc.len() as u32, off_l2_manifest);
    push_dir_header(&mut rsrc, 1);
    push_dir_entry(
        &mut rsrc,
        1,
        off_l3_base + ((n + 2) as u32) * l3_dir_sz,
        true,
    );

    // Level 3: Language directories (0x0409 en-US) -> IMAGE_RESOURCE_DATA_ENTRY
    debug_assert_eq!(rsrc.len() as u32, off_l3_base);
    for i in 0..total_leaves {
        push_dir_header(&mut rsrc, 1);
        push_dir_entry(
            &mut rsrc,
            0x0409,
            off_data_entries + (i as u32) * data_entry_sz,
            false,
        );
    }

    // IMAGE_RESOURCE_DATA_ENTRY table (each OffsetToData needs an ADDR32NB relocation to `.rsrc`)
    debug_assert_eq!(rsrc.len() as u32, off_data_entries);
    for (i, &(data, codepage)) in payloads.iter().enumerate() {
        reloc_vaddrs.push(rsrc.len() as u32);
        rsrc.extend_from_slice(&raw_offsets[i].to_le_bytes()); // OffsetToData
        rsrc.extend_from_slice(&(data.len() as u32).to_le_bytes()); // Size
        rsrc.extend_from_slice(&codepage.to_le_bytes()); // CodePage
        rsrc.extend_from_slice(&0u32.to_le_bytes()); // Reserved
    }

    // Raw payloads (4-byte aligned)
    debug_assert_eq!(rsrc.len() as u32, off_raw_data_base);
    for &(data, _) in &payloads {
        rsrc.extend_from_slice(data);
        pad4(&mut rsrc);
    }

    let (machine, reloc_type): (u16, u16) = match target_arch {
        "aarch64" => (0xAA64, 2), // IMAGE_REL_ARM64_ADDR32NB
        "x86" => (0x014C, 7),     // IMAGE_REL_I386_DIR32NB
        _ => (0x8664, 3),         // IMAGE_REL_AMD64_ADDR32NB
    };

    let raw_ptr = 20u32 + 40u32;
    let reloc_ptr = raw_ptr + rsrc.len() as u32;
    let sym_ptr = reloc_ptr + (reloc_vaddrs.len() as u32) * 10;

    let mut obj = Vec::with_capacity(sym_ptr as usize + 22);
    // 1. COFF File Header (20 bytes)
    obj.extend_from_slice(&machine.to_le_bytes());
    obj.extend_from_slice(&1u16.to_le_bytes()); // NumberOfSections
    obj.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    obj.extend_from_slice(&sym_ptr.to_le_bytes()); // PointerToSymbolTable
    obj.extend_from_slice(&1u32.to_le_bytes()); // NumberOfSymbols
    obj.extend_from_slice(&0u16.to_le_bytes()); // SizeOfOptionalHeader
    obj.extend_from_slice(&0u16.to_le_bytes()); // Characteristics

    // 2. Section Header `.rsrc` (40 bytes)
    obj.extend_from_slice(b".rsrc\0\0\0");
    obj.extend_from_slice(&0u32.to_le_bytes()); // VirtualSize
    obj.extend_from_slice(&0u32.to_le_bytes()); // VirtualAddress
    obj.extend_from_slice(&(rsrc.len() as u32).to_le_bytes()); // SizeOfRawData
    obj.extend_from_slice(&raw_ptr.to_le_bytes()); // PointerToRawData
    obj.extend_from_slice(&reloc_ptr.to_le_bytes()); // PointerToRelocations
    obj.extend_from_slice(&0u32.to_le_bytes()); // PointerToLinenumbers
    obj.extend_from_slice(&(reloc_vaddrs.len() as u16).to_le_bytes()); // NumberOfRelocations
    obj.extend_from_slice(&0u16.to_le_bytes()); // NumberOfLinenumbers
    obj.extend_from_slice(&0x4000_0040u32.to_le_bytes()); // INITIALIZED_DATA | MEM_READ

    // 3. Raw `.rsrc` section
    obj.extend_from_slice(&rsrc);

    // 4. Relocations (10 bytes each)
    for vaddr in reloc_vaddrs {
        obj.extend_from_slice(&vaddr.to_le_bytes());
        obj.extend_from_slice(&0u32.to_le_bytes()); // SymbolTableIndex = 0 (`.rsrc`)
        obj.extend_from_slice(&reloc_type.to_le_bytes());
    }

    // 5. Symbol Table (1 symbol = 18 bytes) + String Table (4 bytes)
    obj.extend_from_slice(b".rsrc\0\0\0");
    obj.extend_from_slice(&0u32.to_le_bytes()); // Value
    obj.extend_from_slice(&1i16.to_le_bytes()); // SectionNumber = 1
    obj.extend_from_slice(&0u16.to_le_bytes()); // Type
    obj.push(3); // IMAGE_SYM_CLASS_STATIC
    obj.push(0); // NumberOfAuxSymbols
    obj.extend_from_slice(&4u32.to_le_bytes()); // Empty COFF string table (length 4)

    obj
}
