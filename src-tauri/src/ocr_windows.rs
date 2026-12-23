//! The text recogniser built into Windows (Windows.Media.Ocr). It works offline: the picture never leaves this PC.

use vex_core::clipboard::RawImage;
use vex_core::screenshot::text::{layout, prepare, Prepared, Recognized, Word};
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

const NO_LANGUAGE: &str = "Windows has no text recognition for your language yet. Add it in Windows Settings > Time & language > Language, under the language's optional features.";

pub fn recognize(img: &RawImage) -> Result<Recognized, String> {
    crate::media_windows::init_com_for_this_thread();
    // Windows answers "none of your languages can be read" with an empty result, which arrives here as an error.
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| NO_LANGUAGE.to_string())?;
    let max = OcrEngine::MaxImageDimension().unwrap_or(2_600);
    read(&engine, prepare(img, max)).map_err(|e| format!("Windows could not read the picture: {}", e.message()))
}

fn read(engine: &OcrEngine, mut place: Prepared) -> windows::core::Result<Recognized> {
    let mut img = std::mem::replace(&mut place.image, RawImage { width: 0, height: 0, rgba: Vec::new() });
    for px in img.rgba.chunks_exact_mut(4) {
        px.swap(0, 2); // RGBA to BGRA
    }
    let writer = DataWriter::new()?;
    writer.WriteBytes(&img.rgba)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&writer.DetachBuffer()?, BitmapPixelFormat::Bgra8, img.width as i32, img.height as i32)?;
    drop(img);
    let result = engine.RecognizeAsync(&bitmap)?.join()?;
    let mut lines = Vec::new();
    for line in result.Lines()? {
        let mut words = Vec::new();
        for w in line.Words()? {
            let r = w.BoundingRect()?;
            words.push(Word { text: w.Text()?.to_string_lossy(), x: r.X, y: r.Y, w: r.Width, h: r.Height });
        }
        lines.push(words);
    }
    Ok(layout(&lines, &place))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use vex_core::screenshot::Rect;
    use std::ffi::c_void;
    use windows::core::w;
    use windows::Win32::Foundation::{COLORREF, RECT};
    use windows::Win32::Graphics::Gdi::*;

    /// Text drawn by Windows itself, black on white.
    fn drawn(text: &str, w: i32, h: i32) -> RawImage {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            let old = SelectObject(dc, bmp.into());
            let font = CreateFontW(-22, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
            let old_font = SelectObject(dc, font.into());
            let mut area = RECT { left: 0, top: 0, right: w, bottom: h };
            FillRect(dc, &area, HBRUSH(GetStockObject(WHITE_BRUSH).0));
            SetTextColor(dc, COLORREF(0));
            SetBkMode(dc, TRANSPARENT);
            area.left = 12;
            area.top = 12;
            DrawTextW(dc, &mut text.encode_utf16().collect::<Vec<u16>>(), &mut area, DT_LEFT);
            let _ = GdiFlush();
            let mut rgba = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
            for px in rgba.chunks_exact_mut(4) {
                px.swap(0, 2);
                px[3] = 255;
            }
            SelectObject(dc, old_font);
            SelectObject(dc, old);
            let _ = DeleteObject(font.into());
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(dc);
            RawImage::new(w as u32, h as u32, rgba).unwrap()
        }
    }

    /// Paint a QR code and a line of text on the screen itself, black on white.
    pub(crate) fn draw_on_screen(area: &Rect, line: &str, code: &str) {
        let mut img = drawn(line, area.w as i32, area.h as i32);
        let qr = qrcode::QrCode::new(code).unwrap();
        let (n, colors, module) = (qr.width(), qr.to_colors(), 5);
        for (y, x) in (0..n * module).flat_map(|y| (0..n * module).map(move |x| (y, x))) {
            if colors[y / module * n + x / module] == qrcode::Color::Dark {
                let at = ((y + 80) * area.w as usize + x + 300) * 4;
                img.rgba[at..at + 3].fill(0);
            }
        }
        for px in img.rgba.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: area.w as i32, biHeight: -(area.h as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        // SAFETY: the picture has exactly the size that `info` says, and the screen's device context is given back.
        unsafe {
            let screen = GetDC(None);
            let (w, h) = (area.w as i32, area.h as i32);
            let rows = SetDIBitsToDevice(screen, area.x, area.y, area.w, area.h, 0, 0, 0, area.h, img.rgba.as_ptr() as *const c_void, &info, DIB_RGB_COLORS);
            let _ = GdiFlush();
            ReleaseDC(None, screen);
            println!("drew {rows} rows of {w} x {h} on the screen");
        }
    }

    /// Says which case `reads_text_that_windows_drew` met, in the CI step that shows output.
    #[test]
    #[ignore = "informational: shows whether this Windows has a text recogniser"]
    fn this_windows_has_a_recogniser() {
        let r = recognize(&drawn("Island settings saved", 420, 60));
        println!("WINDOWS TEXT RECOGNITION: {r:?}");
        assert!(r.is_ok());
    }

    /// Runs the real recogniser. A Windows installation without one is allowed, but then VEX must say what to do.
    #[test]
    fn reads_text_that_windows_drew() {
        match recognize(&drawn("Island settings saved\nSecond line of text", 420, 110)) {
            Ok(r) => {
                println!("recognised: {r:?}");
                assert_eq!(r.text.lines().count(), 2, "{r:?}");
                assert!(r.text.contains("settings saved") && r.text.contains("Second line"), "{r:?}");
                // Where the words are: drawn from 12, 12 on 420 x 110, the second line under the first.
                let (first, second) = (&r.at[0], r.at.iter().find(|w| w.line == 1).unwrap());
                assert!(first.area.x < 0.06 && first.area.y > 0.05 && first.area.y < 0.3, "{first:?}");
                assert!(second.area.y > first.area.y + 0.1 && second.area.x < 0.06, "{second:?}");
            }
            Err(e) => {
                println!("no recogniser on this Windows: {e}");
                assert_eq!(e, NO_LANGUAGE);
            }
        }
    }

    #[test]
    fn a_picture_without_text_is_not_an_error() {
        if let Ok(r) = recognize(&RawImage::new(30, 20, vec![255; 30 * 20 * 4]).unwrap()) {
            assert_eq!(r.words, 0, "{r:?}");
        }
    }
}
