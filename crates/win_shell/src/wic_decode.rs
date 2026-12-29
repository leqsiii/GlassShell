//! Decodes a picture with WIC, scaled down so its longest side fits a limit.

use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CoCreateInstance, IStream, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::UI::Shell::{SHCreateMemStream, SHCreateStreamOnFileW};

/// Width, height and premultiplied BGRA pixels.
pub type DecodedImage = (u32, u32, Vec<u8>);

/// Decodes a file. `accept` sees the size of the source before anything is allocated for it.
pub fn decode_file_fit(
    path: &std::path::Path,
    max_dim: u32,
    accept: impl Fn(u32, u32) -> bool,
) -> Option<DecodedImage> {
    let _com = crate::ComApartmentGuard::ensure_any().ok()?;
    let path_h = windows::core::HSTRING::from(path.as_os_str());
    // SAFETY: `path_h` outlives the call and the stream is an owned COM pointer.
    let stream = unsafe { SHCreateStreamOnFileW(&path_h, STGM_READ.0) }.ok()?;
    decode_stream_fit(&stream, max_dim, 1, accept)
}

/// Decodes bytes in memory. The caller has COM ready on this thread.
pub(crate) fn decode_bytes_fit(
    raw: &[u8],
    max_dim: u32,
    min_dim: u32,
    accept: impl Fn(u32, u32) -> bool,
) -> Option<DecodedImage> {
    // SAFETY: the stream copies `raw`.
    let stream = unsafe { SHCreateMemStream(Some(raw)) }?;
    decode_stream_fit(&stream, max_dim, min_dim, accept)
}

fn decode_stream_fit(
    stream: &IStream,
    max_dim: u32,
    min_dim: u32,
    accept: impl Fn(u32, u32) -> bool,
) -> Option<DecodedImage> {
    // SAFETY: COM is ready on this thread, every WIC interface is an owned pointer, and
    // `CopyPixels` writes into a buffer of exactly `stride * dst_h` bytes.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut src_w, mut src_h) = (0u32, 0u32);
        frame.GetSize(&mut src_w, &mut src_h).ok()?;
        if src_w == 0 || src_h == 0 || !accept(src_w, src_h) {
            return None;
        }
        let scale = (max_dim as f64 / src_w.max(src_h) as f64).min(1.0);
        let fit = |side: u32| ((side as f64 * scale).round() as u32).max(min_dim);
        let (dst_w, dst_h) = (fit(src_w), fit(src_h));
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
        let mut pixels = vec![0u8; (stride as usize).checked_mul(dst_h as usize)?];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut pixels)
            .ok()?;
        Some((dst_w, dst_h, pixels))
    }
}
