//! A crosshair that is visible on any background. The one in Windows inverts
//! what is under it, so it disappears on the dimmed, mid-grey desktop.

use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dot {
    Clear,
    Black,
    White,
}

/// Rows of a `size` × `size` picture, centred on the middle.
fn cross(size: i32) -> Vec<Dot> {
    let line = (size / 32).max(1);
    let (low, high) = (size / 2 - (line - 1) / 2, size / 2 + line / 2);
    // Within the line widened by `by`, and as long as the picture without its outline.
    let on = |across: i32, along: i32, by: i32| (low - by..=high + by).contains(&across) && (1 - by..size - 1 + by).contains(&along);
    let dot = |x: i32, y: i32| {
        if on(x, y, 0) || on(y, x, 0) {
            Dot::White
        } else if on(x, y, 1) || on(y, x, 1) {
            Dot::Black
        } else {
            Dot::Clear
        }
    };
    (0..size * size).map(|i| dot(i % size, i / size)).collect()
}

/// The AND and XOR masks Windows wants, one bit per dot.
fn masks(dots: &[Dot]) -> (Vec<u8>, Vec<u8>) {
    let pack = |kind: Dot| dots.chunks(8).map(|c| c.iter().fold(0, |b, d| b << 1 | u8::from(*d == kind))).collect();
    (pack(Dot::Clear), pack(Dot::White))
}

pub fn crosshair() -> HCURSOR {
    thread_local! {
        static CURSOR: HCURSOR = create();
    }
    CURSOR.with(|c| *c)
}

fn create() -> HCURSOR {
    unsafe {
        // Mask rows are padded to 16 dots.
        let size = (GetSystemMetrics(SM_CXCURSOR) / 16 * 16).max(32);
        let (and, xor) = masks(&cross(size));
        CreateCursor(None, size / 2, size / 2, size, size, and.as_ptr().cast(), xor.as_ptr().cast())
            .or_else(|_| LoadCursorW(None, IDC_CROSS))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cross_is_white_with_a_black_outline_all_around() {
        for size in [32, 48, 64] {
            let c = cross(size);
            let at = |x: i32, y: i32| c[(y * size + x) as usize];
            let m = size / 2;
            assert_eq!(at(m, m), Dot::White);
            assert_eq!(at(0, 0), Dot::Clear);
            assert_eq!(at(m, 0), Dot::Black);
            for y in 0..size {
                for x in 0..size {
                    if at(x, y) == Dot::White {
                        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                            assert_ne!(at(x + dx, y + dy), Dot::Clear, "{size}: {x} {y}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn masks_encode_the_three_kinds_of_dots() {
        let dots = [Dot::Clear, Dot::Black, Dot::White].into_iter().chain([Dot::Clear; 13]).collect::<Vec<_>>();
        assert_eq!(masks(&dots), (vec![0b1001_1111, 0xFF], vec![0b0010_0000, 0]));
    }

    #[test]
    fn windows_draws_it_on_any_background() {
        use windows::Win32::Foundation::*;
        use windows::Win32::Graphics::Gdi::*;
        unsafe {
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, 128, 128);
            let old = SelectObject(dc, bitmap.into());
            for grey in [0x00_0000, 0x80_8080, 0xFF_FFFF] {
                let brush = CreateSolidBrush(COLORREF(grey));
                FillRect(dc, &RECT { left: 0, top: 0, right: 128, bottom: 128 }, brush);
                let _ = DeleteObject(brush.into());
                DrawIconEx(dc, 0, 0, HICON(crosshair().0), 0, 0, 0, None, DI_NORMAL).unwrap();
                let m = (GetSystemMetrics(SM_CXCURSOR) / 16 * 16).max(32) / 2;
                assert_eq!(GetPixel(dc, m, m).0, 0xFF_FFFF);
                assert_eq!(GetPixel(dc, m, 0).0, 0);
                assert_eq!(GetPixel(dc, 0, 0).0, grey);
            }
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
        }
    }
}
