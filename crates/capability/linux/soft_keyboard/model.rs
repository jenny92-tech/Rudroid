//! Portable key grid and Unicode editing. No window, controller, VM or game policy.
#![forbid(unsafe_code)]
pub const LOWER: &str = "1234567890qwertyuiopasdfghjkl-zxcvbnm_.@";
pub const UPPER: &str = "1234567890QWERTYUIOPASDFGHJKL-ZXCVBNM_.@";
// The letter grid supplies '-' and '_'. Keep the phone corners fixed.
pub const SYMBOLS: &str = concat!(
    "123!@$%^&+",
    "456()[]{}|",
    "789<>?/\\:;",
    "*0#\"'\x60~=,.",
);
pub const PHONE_COLS: usize = 3;
pub const NAMES: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ-_ .0123456789";
pub const PAGES: [&str; 4] = [LOWER, UPPER, SYMBOLS, NAMES];

// Edges in half-key units. Use the same geometry for layout and D-pad travel.
// Case, symbols, clear, space, delete, confirm.
pub const ACTION_EDGES: [usize; 7] = [0, 3, 6, 10, 13, 16, 20];
pub const KEY_COUNT: usize = 40 + ACTION_EDGES.len() - 1;
pub fn step(focus: usize, action: usize) -> usize {
    match (focus, action) {
        (0..=39, 0) => focus / 10 * 10 + (focus + 9) % 10,
        (0..=39, 1) => focus / 10 * 10 + (focus + 1) % 10,

        (10..=39, 2) => focus - 10,
        (0..=29, 3) => focus + 10,
        (0..=9, 2) | (30..=39, 3) => {
            40 + ACTION_EDGES[1..].partition_point(|&end| end < 2 * (focus % 10) + 1)
        }
        (40..KEY_COUNT, 0) => if focus == 40 { KEY_COUNT - 1 } else { focus - 1 },
        (40..KEY_COUNT, 1) => if focus + 1 == KEY_COUNT { 40 } else { focus + 1 },
        (40..KEY_COUNT, 2 | 3) => {
            let col = (ACTION_EDGES[focus - 40] + ACTION_EDGES[focus - 39]) / 4;
            if action == 2 { 30 + col } else { col }
        }
        _ => focus,
    }
}

// Start at 1 or in the first row of the adjacent punctuation block.
pub fn combined_focus(focus: usize, digits: bool) -> usize {
    if digits { 0 } else { PHONE_COLS + (focus % 10).min(9 - PHONE_COLS) }
}

// Preserve case across a temporary visit to the symbol page.
pub fn mode(mode: usize, symbols: bool) -> usize {
    mode ^ if symbols { 2 } else { 1 }
}

pub fn bounded(mut text: Vec<u16>, limit: usize) -> Vec<u16> {
    if text.len() > limit {
        let split = limit > 0
            && (0xd800..=0xdbff).contains(&text[limit - 1])
            && (0xdc00..=0xdfff).contains(&text[limit]);
        text.truncate(limit - usize::from(split));
    }
    text
}
pub fn edit(text: &mut Vec<u16>, limit: usize, insert: Option<char>) {
    if let Some(c) = insert {
        if text.len() + c.len_utf16() <= limit {
            text.extend_from_slice(c.encode_utf16(&mut [0; 2]));
        }
    } else if let Some(0xdc00..=0xdfff) = text.pop() {
        if matches!(text.last(), Some(0xd800..=0xdbff)) {
            text.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn combined_grid() {
        for (row,expected) in SYMBOLS.as_bytes().chunks_exact(10).zip([b"123",b"456",b"789",b"*0#"]) {
            assert_eq!(&row[..PHONE_COLS],expected);
            assert!(row[PHONE_COLS..].iter().all(u8::is_ascii_punctuation));
        }
        assert_eq!(SYMBOLS.bytes().collect::<std::collections::HashSet<_>>().len(),40);
        for c in (33u8..=126).filter(u8::is_ascii_punctuation) {
            assert!(SYMBOLS.bytes().chain(LOWER.bytes()).any(|b| b == c));
        }
        assert_eq!(combined_focus(11,false),4);
        assert_eq!(combined_focus(11,true),0);
    }

    #[test]
    fn layout_and_edit() {
        for p in PAGES {
            assert_eq!(p.len(), 40);
        }
        for c in 33..=126 {
            assert!(PAGES[..3].iter().any(|p| p.as_bytes().contains(&c)));
        }
        for k in 40..KEY_COUNT {
            assert_eq!(step(step(k, 2), 3), k);
            assert_eq!(step(step(k, 3), 2), k);
        }
        for k in 0..KEY_COUNT {
            assert_eq!(step(step(k, 0), 1), k);
        }
        assert_eq!(mode(mode(1, true), true), 1);
        let mut t = vec![];
        edit(&mut t, 2, Some('🎮'));
        edit(&mut t, 2, Some('x'));
        assert_eq!(t.len(), 2);
        assert!(bounded(t.clone(), 1).is_empty());
        edit(&mut t, 2, None);
        assert!(t.is_empty());
    }
}
