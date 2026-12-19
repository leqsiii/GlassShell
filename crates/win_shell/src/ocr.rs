//! Offline Windows OCR (`Windows.Media.Ocr`) + bounded native WIC image decoding.
//!
//! Uses only OS-built-in WinRT OCR (`+0 MB` binary overhead), runs strictly with
//! `ComApartmentGuard`, wraps native calls in `catch_unwind`, uses `.get()` on WinRT
//! `IAsyncOperation` (`windows = "0.58"`), and enforces hard image size/path guards.

use crate::com_guard::{ensure_process_mta_alive, ComApartmentGuard};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::UI::Shell::SHCreateStreamOnFileW;

/// Maximum pixel count permitted for WIC decode / OCR input (16 MP).
pub const MAX_OCR_IMAGE_PIXELS: u64 = 16_000_000;
/// Maximum single edge supported safely across all Windows 10/11 OCR builds.
pub const MAX_OCR_LONG_EDGE: u32 = 2600;
/// Maximum input edge accepted prior to downscaling.
pub const MAX_WIC_SOURCE_EDGE: u32 = 8192;

/// Image extensions decoded natively via WIC and eligible for offline Windows OCR.
pub const SUPPORTED_IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "jpe", "jfif", "bmp", "gif", "tif", "tiff", "webp", "ico",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcrTextResult {
    pub text: String,
    pub language_tag: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OcrError {
    InvalidInput,
    NoLanguageInstalled,
    DecodeFailed,
    EngineFailed(String),
}

/// Returns `true` when `path` has a local WIC-supported raster image extension.
pub fn is_supported_image_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            let low = ext.to_ascii_lowercase();
            SUPPORTED_IMAGE_EXTENSIONS.contains(&low.as_str())
        })
        .unwrap_or(false)
}

/// Rejects UNC (`\\server\...`), Win32 device (`\\.\`, `\\?\`), and NT (`\??\`) paths so preview
/// and OCR helpers never trigger SMB authentication or hang on device nodes.
pub fn is_safe_local_preview_path(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with(r"\\")
        || trimmed.starts_with(r"\??\")
        || trimmed.starts_with("//")
    {
        return false;
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() < 3 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return false;
    }
    if bytes[2] != b'\\' && bytes[2] != b'/' {
        return false;
    }
    // Reject NTFS alternate data streams after the drive colon.
    if trimmed[2..].contains(':') {
        return false;
    }
    true
}

/// Validates BGRA dimensions & slice length with checked arithmetic before touching WinRT.
pub fn validate_ocr_bgra_input(width: u32, height: u32, bgra_len: usize) -> Option<(u32, u32)> {
    if width == 0 || height == 0 || width > MAX_WIC_SOURCE_EDGE || height > MAX_WIC_SOURCE_EDGE {
        return None;
    }
    let pixels = (width as u64).checked_mul(height as u64)?;
    if pixels > MAX_OCR_IMAGE_PIXELS {
        return None;
    }
    let expected = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if bgra_len < expected {
        return None;
    }
    Some((width, height))
}

/// Decodes a local image file via native WIC to premultiplied 32bpp BGRA (`PBGRA`), downscaling
/// proportionally so the longest side never exceeds `max_dim` (`64..=2600`).
pub fn decode_image_file_bgra_bounded(path: &Path, max_dim: u32) -> Option<(u32, u32, Vec<u8>)> {
    if !is_safe_local_preview_path(path) || !path.is_file() {
        return None;
    }
    let _com = ComApartmentGuard::ensure_any().ok()?;
    let max_d = max_dim.clamp(64, MAX_OCR_LONG_EDGE);
    let path_h = HSTRING::from(path.as_os_str());
    // SAFETY: COM apartment is initialized by `_com`; all WIC interfaces are owned RAII COM
    // pointers, dimensions are validated before allocating, and `CopyPixels` writes into a
    // checked `stride * dst_h` buffer.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = SHCreateStreamOnFileW(&path_h, STGM_READ.0).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let mut src_w = 0u32;
        let mut src_h = 0u32;
        frame.GetSize(&mut src_w, &mut src_h).ok()?;
        if src_w == 0
            || src_h == 0
            || src_w.max(src_h) > MAX_WIC_SOURCE_EDGE
            || (src_w as u64).checked_mul(src_h as u64)? > MAX_OCR_IMAGE_PIXELS
        {
            return None;
        }
        let (dst_w, dst_h) = if src_w.max(src_h) > max_d {
            let scale = max_d as f64 / src_w.max(src_h) as f64;
            (
                (src_w as f64 * scale).round().max(1.0) as u32,
                (src_h as f64 * scale).round().max(1.0) as u32,
            )
        } else {
            (src_w, src_h)
        };
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&frame, dst_w, dst_h, WICBitmapInterpolationModeFant)
            .ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let stride = dst_w.checked_mul(4)?;
        let total_bytes = (stride as usize).checked_mul(dst_h as usize)?;
        let mut buf = vec![0u8; total_bytes];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut buf)
            .ok()?;
        Some((dst_w, dst_h, buf))
    }
}

fn create_ocr_engine() -> Result<OcrEngine, OcrError> {
    if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
        return Ok(engine);
    }
    if let Ok(langs) = OcrEngine::AvailableRecognizerLanguages() {
        let count = langs.Size().unwrap_or(0);
        for i in 0..count {
            if let Ok(lang) = langs.GetAt(i) {
                if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang) {
                    return Ok(engine);
                }
            }
        }
    }
    if let Ok(en) = Language::CreateLanguage(&HSTRING::from("en-US")) {
        if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&en) {
            return Ok(engine);
        }
    }
    Err(OcrError::NoLanguageInstalled)
}

/// Returns `true` if Windows has at least one offline OCR recognizer language installed.
pub fn is_windows_ocr_available() -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        let _ = ensure_process_mta_alive();
        let Ok(_com) = ComApartmentGuard::ensure_any() else {
            return false;
        };
        let ok = create_ocr_engine().is_ok();
        drop(_com);
        ok
    }))
    .unwrap_or(false)
}

/// Runs offline Windows OCR on a BGRA8 pixel buffer (must be called off the UI thread).
pub fn recognize_text_from_bgra(
    width: u32,
    height: u32,
    bgra: &[u8],
) -> Result<OcrTextResult, OcrError> {
    validate_ocr_bgra_input(width, height, bgra.len()).ok_or(OcrError::InvalidInput)?;
    let expected = (width as usize) * (height as usize) * 4;
    let pixels = &bgra[..expected];

    catch_unwind(AssertUnwindSafe(|| {
        let _ = ensure_process_mta_alive();
        let _com = ComApartmentGuard::ensure_any()
            .map_err(|e| OcrError::EngineFailed(format!("COM init failed: {e}")))?;
        let res = (|| -> Result<OcrTextResult, OcrError> {
            let engine = create_ocr_engine()?;
            let max_dim = OcrEngine::MaxImageDimension()
                .unwrap_or(MAX_OCR_LONG_EDGE)
                .clamp(64, MAX_WIC_SOURCE_EDGE);
            if width > max_dim || height > max_dim {
                return Err(OcrError::InvalidInput);
            }

            let writer = DataWriter::new().map_err(|e| OcrError::EngineFailed(e.to_string()))?;
            writer
                .WriteBytes(pixels)
                .map_err(|e| OcrError::EngineFailed(e.to_string()))?;
            let buffer = writer
                .DetachBuffer()
                .map_err(|e| OcrError::EngineFailed(e.to_string()))?;
            let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
                &buffer,
                BitmapPixelFormat::Bgra8,
                width as i32,
                height as i32,
            )
            .map_err(|e| OcrError::EngineFailed(e.to_string()))?;

            // `windows = "0.58"` uses `.get()` (not `.join()`) on WinRT `IAsyncOperation<T>`.
            let ocr_result = engine
                .RecognizeAsync(&bitmap)
                .map_err(|e| OcrError::EngineFailed(e.to_string()))?
                .get()
                .map_err(|e| OcrError::EngineFailed(e.to_string()))?;

            let mut lines_out = Vec::new();
            if let Ok(lines) = ocr_result.Lines() {
                for line in lines {
                    if let Ok(t) = line.Text() {
                        let s = t.to_string();
                        if !s.trim().is_empty() {
                            lines_out.push(s);
                        }
                    }
                }
            }
            let text = if !lines_out.is_empty() {
                lines_out.join("\n")
            } else {
                ocr_result
                    .Text()
                    .map(|t| t.to_string().trim().to_string())
                    .unwrap_or_default()
            };
            let language_tag = engine
                .RecognizerLanguage()
                .ok()
                .and_then(|l| l.LanguageTag().ok())
                .map(|t| t.to_string())
                .unwrap_or_default();
            Ok(OcrTextResult {
                text,
                language_tag,
                width,
                height,
            })
        })();
        drop(_com);
        res
    }))
    .unwrap_or_else(|_| Err(OcrError::EngineFailed("OCR panicked".into())))
}

/// Decodes a local image file via WIC and runs offline `Windows.Media.Ocr` on it (call off UI thread).
pub fn recognize_text_from_image_file(path: &Path) -> Result<OcrTextResult, OcrError> {
    if !is_safe_local_preview_path(path) || !is_supported_image_extension(path) {
        return Err(OcrError::InvalidInput);
    }
    let (w, h, bgra) =
        decode_image_file_bgra_bounded(path, MAX_OCR_LONG_EDGE).ok_or(OcrError::DecodeFailed)?;
    recognize_text_from_bgra(w, h, &bgra)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocr_path_and_buffer_validators_reject_unc_device_and_oversized_inputs() {
        assert!(is_safe_local_preview_path(Path::new(
            r"C:\Users\demo\pic.png"
        )));
        assert!(!is_safe_local_preview_path(Path::new(
            r"\\server\share\pic.png"
        )));
        assert!(!is_safe_local_preview_path(Path::new(
            r"\\.\PhysicalDrive0"
        )));
        assert!(!is_safe_local_preview_path(Path::new(r"\??\C:\pic.png")));
        assert!(!is_safe_local_preview_path(Path::new(
            r"C:\demo\pic.png:ads"
        )));

        assert!(is_supported_image_extension(Path::new("shot.PNG")));
        assert!(is_supported_image_extension(Path::new("photo.jpeg")));
        assert!(!is_supported_image_extension(Path::new("script.exe")));

        assert_eq!(validate_ocr_bgra_input(0, 10, 400), None);
        assert_eq!(validate_ocr_bgra_input(10, 10, 399), None);
        assert_eq!(validate_ocr_bgra_input(10, 10, 400), Some((10, 10)));
        assert_eq!(validate_ocr_bgra_input(8193, 10, 1_000_000), None);
    }

    #[test]
    fn ocr_availability_and_blank_bgra_probe_are_safe() {
        let _ = is_windows_ocr_available();
        let blank = vec![255u8; 32 * 32 * 4];
        match recognize_text_from_bgra(32, 32, &blank) {
            Ok(res) => assert!(res.text.is_empty()),
            Err(OcrError::NoLanguageInstalled | OcrError::EngineFailed(_)) => {}
            Err(other) => panic!("unexpected OCR error on valid blank image: {other:?}"),
        }
    }
}
