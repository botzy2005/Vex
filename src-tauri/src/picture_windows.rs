//! Opening a picture file with the decoders Windows has (JPEG, PNG, WebP, HEIC when installed, and so on).

use std::path::Path;
use vex_core::clipboard::{image::MAX_PIXELS, RawImage};
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode};
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

const MAX_FILE: u64 = 100 * 1024 * 1024;

pub fn open(path: &Path) -> Result<RawImage, String> {
    let size = std::fs::metadata(path).map_err(|_| "That file no longer exists.".to_string())?.len();
    if size > MAX_FILE {
        return Err("That picture is too large to open here.".into());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("The picture could not be read: {e}"))?;
    crate::media_windows::init_com_for_this_thread();
    match decode(&bytes) {
        Ok(Some(p)) => Ok(p),
        _ => Err("Windows cannot open this kind of picture.".into()),
    }
}

fn decode(bytes: &[u8]) -> windows::core::Result<Option<RawImage>> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(bytes)?;
    let stream = InMemoryRandomAccessStream::new()?;
    stream.WriteAsync(&writer.DetachBuffer()?)?.join()?;
    stream.Seek(0)?;
    let d = BitmapDecoder::CreateAsync(&stream)?.join()?;
    let (w, h) = (d.PixelWidth()?, d.PixelHeight()?);
    if w == 0 || h == 0 {
        return Ok(None);
    }
    // A photo with more pixels than VEX handles is made smaller while it is read.
    let scale = (MAX_PIXELS as f64 / (f64::from(w) * f64::from(h))).sqrt().min(1.0);
    let side = |n: u32| ((f64::from(n) * scale) as u32).max(1);
    let t = BitmapTransform::new()?;
    t.SetScaledWidth(side(w))?;
    t.SetScaledHeight(side(h))?;
    t.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    let px = d.GetPixelDataTransformedAsync(BitmapPixelFormat::Rgba8, BitmapAlphaMode::Straight, &t, ExifOrientationMode::RespectExifOrientation, ColorManagementMode::ColorManageToSRgb)?.join()?;
    // A photo taken on its side comes out upright, with its sides exchanged.
    let turned = d.OrientedPixelWidth()? != w;
    let (w, h) = if turned { (side(h), side(w)) } else { (side(w), side(h)) };
    Ok(RawImage::new(w, h, px.DetachPixelData()?.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use vex_core::clipboard::image::encode_png;

    #[test]
    fn a_picture_file_is_opened_and_anything_else_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut rgba = vec![255u8; 40 * 30 * 4];
        rgba[..4].copy_from_slice(&[10, 20, 30, 255]);
        let img = RawImage::new(40, 30, rgba).unwrap();
        let p = dir.path().join("a.png");
        std::fs::write(&p, encode_png(&img).unwrap()).unwrap();
        let back = open(&p).unwrap();
        assert_eq!((back.width, back.height, &back.rgba[..4]), (40, 30, &[10, 20, 30, 255][..]));
        std::fs::write(&p, b"not a picture").unwrap();
        assert!(open(&p).is_err() && open(&dir.path().join("none.jpg")).is_err());
    }
}
