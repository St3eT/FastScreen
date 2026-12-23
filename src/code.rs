//! Reads QR codes in a picture.

use rqrr::PreparedImage;

use crate::screenshot::Image;

/// Text of the first code from the top.
pub fn read(image: &Image) -> Option<String> {
    let (w, h) = (image.w as usize, image.h as usize);
    let gray: Vec<u8> = image.bgra.as_chunks::<4>().0.iter().map(|p| ((u32::from(p[0]) + 2 * u32::from(p[2]) + 5 * u32::from(p[1])) / 8) as u8).collect();
    // Some codes are light on a dark background.
    [0, 255].into_iter().find_map(|flip| {
        let mut prepared = PreparedImage::prepare_from_greyscale(w, h, |x, y| gray[y * w + x] ^ flip);
        let mut grids = prepared.detect_grids();
        grids.sort_by_key(|g| g.bounds[0].y);
        grids.iter().find_map(|g| {
            let mut bytes = Vec::new();
            g.decode_to(&mut bytes).ok()?;
            // Old codes use Latin 1.
            let text = String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().into_iter().map(char::from).collect());
            (!text.trim().is_empty()).then_some(text)
        })
    })
}

/// The most characters the panel shows.
pub const LONGEST: usize = 240;

/// Whether `text` is a web address, the only thing that may be opened. It has
/// to be seen whole, and nothing may stand before the name of the server.
pub fn is_link(text: &str) -> bool {
    let start = |s: &str| text.get(..s.len()).is_some_and(|t| t.eq_ignore_ascii_case(s)) && text.len() > s.len();
    let server = text.split(['/', '\\', '?', '#']).nth(2).unwrap_or("");
    let plain = shown(text, LONGEST) == text && !text.contains(|c: char| c.is_whitespace() || c == '"');
    (start("https://") || start("http://")) && plain && !server.contains('@')
}

/// One line for the panel, at most `length` characters. Invisible characters
/// become spaces, because they could make an address look like another one.
pub fn shown(text: &str, length: usize) -> String {
    let hidden = |c: char| c.is_control() || matches!(c, '\u{AD}' | '\u{61C}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}');
    let line: String = text.trim().chars().map(|c| if hidden(c) { ' ' } else { c }).collect();
    if line.chars().count() <= length { line } else { line.chars().take(length - 1).chain(['…']).collect() }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use qrcodegen::{QrCode, QrCodeEcc};

    /// A code on a plain background with `side` pixels per module.
    pub fn picture(text: &str, side: i32, colors: (u8, u8)) -> Image {
        let code = QrCode::encode_text(text, QrCodeEcc::Medium).unwrap();
        let (w, h) = (code.size() * side + 180, code.size() * side + 90);
        let dark = |x: i32, y: i32| x >= 70 && y >= 40 && code.get_module((x - 70) / side, (y - 40) / side);
        let bgra = (0..w * h).flat_map(|i| {
            let v = if dark(i % w, i / w) { colors.0 } else { colors.1 };
            [v, v, v, 255]
        });
        Image { w: w as u32, h: h as u32, bgra: bgra.collect() }
    }

    #[test]
    fn codes_are_read_whatever_their_size_and_colors() {
        for text in ["https://example.com/a?b=1", "Příliš žluťoučký kůň 😀"] {
            for (side, colors) in [(2, (0, 255)), (4, (40, 200)), (9, (0, 255)), (5, (240, 20))] {
                assert_eq!(read(&picture(text, side, colors)).as_deref(), Some(text), "{side} px, {colors:?}");
            }
        }
    }

    #[test]
    fn picture_without_a_code_gives_nothing() {
        assert_eq!(read(&Image { w: 1, h: 1, bgra: vec![255; 4] }), None);
        let noise = (0u32..300 * 200).flat_map(|i| [(i.wrapping_mul(2_654_435_761) >> 24) as u8; 4]).collect();
        assert_eq!(read(&Image { w: 300, h: 200, bgra: noise }), None);
    }

    #[test]
    fn only_web_addresses_can_be_opened() {
        assert!(is_link("https://example.com") && is_link("HTTP://EXAMPLE.COM/a"));
        for text in ["", "https://", "file:///C:/a.exe", r"C:\a.exe", "ms-settings:", "javascript:alert(1)", "https://a.com b", "https://a.com\n", " https://a.com", "https://a\" /x", "žluť"] {
            assert!(!is_link(text), "{text}");
        }
    }

    #[test]
    fn misleading_addresses_cannot_be_opened() {
        let long = format!("https://bank.example%2F{}@evil.example", "a".repeat(300));
        for text in [&long, "https://bank.example@evil.example/", "https://a.com/\u{202E}gpj", "https://a.com/\u{AD}b", "https://a.com/\u{61C}b"] {
            assert!(!is_link(text), "{text}");
        }
        assert!(is_link("https://a.com/@user?mail=a@b.cz"));
    }

    #[test]
    fn shown_text_hides_nothing() {
        assert_eq!(shown("a\nb\u{202E}c", 10), "a b c");
        assert_eq!(shown("žluťoučký", 5), "žluť…");
    }
}
