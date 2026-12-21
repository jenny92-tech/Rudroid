//! Handheld keyboard interaction. No JNI, SDL, player or game policy.
#![forbid(unsafe_code)]
#[path="stick.rs"]
mod stick;
use super::keyboard::{self, ACTION_EDGES, PAGES};
use rudroid_common::keyboard_overlay::KeyboardFrame;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Direction(usize), Pick, Case, Symbols, Digits, Shift,
    Delete, Clear, Reveal, Accept, Cancel, Character(char),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Effect { Ignore, Draw, Changed, Accept, Cancel }

#[derive(Default, Copy, Clone)]
struct Cursor {
    index: usize,
    mode: usize,
    column: Option<usize>,
}
pub struct Pad {
    cursor: Cursor,
    letters: Option<Cursor>,
    digits: Option<(Cursor, Option<Cursor>)>,
    analog: Option<(usize, Instant)>,
    shift: bool,
    masked: bool,
    undo: Option<Vec<u16>>,
    repeat: Option<(Key, Instant)>,
    down: Vec<Key>,
    submit_pick: bool,
    pub value: Vec<u16>,
    limit: usize,
}

impl Pad {
    pub fn new(value: Vec<u16>, limit: usize, secure: bool, numeric: bool) -> Self {
        Self {
            cursor: Cursor { mode: if numeric { 2 } else { 0 }, ..Cursor::default() }, letters: numeric.then(Cursor::default),
            digits: None, analog: None, shift: false, masked: secure, undo: None,
            repeat: None, down: Vec::new(), submit_pick: false, value, limit,
        }
    }
    pub fn replace(&mut self, value: Vec<u16>) {
        self.value = value;
        self.undo = None;
    }
    fn page(&self) -> usize {
        if self.shift { 1 } else { self.cursor.mode.min(2) }
    }
    pub fn frame(&self) -> KeyboardFrame {
        let mut f = KeyboardFrame {
            focus: self.cursor.index as u8, page: self.page() as u8,
            masked: self.masked as u8, undo: self.undo.is_some() as u8,
            cells: [0;40], preview: [0;40], edges: ACTION_EDGES.map(|n| n as u8),
        };
        f.cells.copy_from_slice(PAGES[self.page()].as_bytes());
        // Limit only the display tail. Never pass a hidden value to graphics.
        let tail = &self.value[self.value.len().saturating_sub(80)..];
        let text = String::from_utf16_lossy(tail);
        let mut chars = text.chars().rev().take(40).map(|c| {
            if self.masked { b'*' } else if c.is_ascii_graphic() || c == ' ' { c as u8 } else { b'?' }
        }).collect::<Vec<_>>();
        chars.reverse();
        f.preview[..chars.len()].copy_from_slice(&chars);
        f
    }
    fn travel(&mut self, direction: usize) {
        let c = &mut self.cursor;
        let next = keyboard::step(c.index, direction);
        if c.index < 40 && next >= 40 { c.column = Some(c.index % 10); }
        if c.index >= 40 {
            if let Some(col) = c.column.take() {
                if next < 40 { c.index = next / 10 * 10 + col; return; }
            }
        }
        c.index = next;
    }
    fn activate(&mut self, mut key: Key) -> Effect {
        use Key::*;
        let from_grid = key == Pick;
        if from_grid {
            let i = self.cursor.index;
            key = if i < 40 {
                Character(PAGES[self.page()].as_bytes()[i] as char)
            } else {
                [Case, Symbols, Clear, Character(' '), Delete, Accept][i-40]
            };
        }
        match key {
            Direction(d) => self.travel(d),
            Accept => return Effect::Accept,
            Cancel => return Effect::Cancel,
            Character(ch) => {
                if self.value.len()+ch.len_utf16()>self.limit { return Effect::Ignore; }
                self.undo = None;
                keyboard::edit(&mut self.value, self.limit, Some(ch));
                return Effect::Changed;
            }
            Delete => {
                if self.value.is_empty() { return Effect::Ignore; }
                keyboard::edit(&mut self.value,self.limit,None);
                return Effect::Changed;
            }
            Clear => {
                if let Some(saved) = self.undo.take() { self.value = saved; }
                else if !self.value.is_empty() { self.undo = Some(std::mem::take(&mut self.value)); }
                else { return Effect::Ignore; }
                return Effect::Changed;
            }
            Reveal => self.masked = !self.masked,
            Shift => self.shift = true,
            Digits => {
                self.digits = Some((self.cursor, self.letters));
                self.letters.get_or_insert(self.cursor);
                self.cursor = Cursor { mode: 2, ..Cursor::default() };
            }
            Case | Symbols => {
                // A deliberate page change supersedes the temporary shortcut.
                self.digits = None;
                if key == Case {
                    if let Some(saved)=self.letters.take() { self.cursor=saved; }
                    self.cursor.mode=keyboard::mode(self.cursor.mode,false);
                } else if let Some(saved)=self.letters.take() {
                    self.cursor=saved;
                } else {
                    self.letters=Some(self.cursor);
                    if !from_grid {
                        self.cursor.index=keyboard::combined_focus(self.cursor.index,false);
                        self.cursor.column=None;
                    }
                    self.cursor.mode=2; // letters already remembers the case
                }
            }
            Pick => unreachable!(),
        }
        Effect::Draw
    }
    pub fn event(&mut self, key: Key, pressed: bool, now: Instant) -> Effect {
        use Key::*;
        if pressed {
            if self.down.contains(&key) { return Effect::Ignore; }
            self.down.push(key);
            // Some SDL profiles also synthesize D-pad keys for the same stick.
            if let Direction(dir) = key {
                if self.analog.is_some_and(|(active, _)| active == dir) {
                    return Effect::Ignore;
                }
            }
            if matches!(key, Direction(_) | Delete) {
                self.repeat = Some((key, now + Duration::from_millis(if key==Delete {360} else {230})));
            }
            // Insert on press, before a shoulder can be released. Only defer
            // closing actions so their button-up cannot leak to the game.
            if key==Pick {
                self.submit_pick=self.cursor.index==45;
                if self.submit_pick { return Effect::Ignore; }
            }
            if matches!(key, Accept | Cancel) { return Effect::Ignore; }
            return self.activate(key);
        }
        let Some(i) = self.down.iter().position(|k| *k == key) else {return Effect::Ignore;};
        self.down.swap_remove(i);
        if self.repeat.is_some_and(|r| r.0==key) {self.repeat=None;}
        if key == Digits {
            if let Some((cursor,letters))=self.digits.take() {
                self.cursor=cursor;
                self.letters=letters;
                return Effect::Draw;
            }
        }
        if key == Shift {self.shift=false;return Effect::Draw;}
        if key==Pick && std::mem::take(&mut self.submit_pick) {
            if self.cursor.index==45 {return Effect::Accept;}
        }
        if matches!(key, Accept | Cancel) { return self.activate(key); }
        Effect::Ignore
    }
    pub fn motion(&mut self, axes: [f32; 4], now: Instant) -> Effect {
        let old = self.analog.map(|(dir, _)| dir);
        let direction = stick::direction(axes, old);
        if direction == old { return Effect::Ignore; }
        self.analog = direction.map(|dir| (dir, now + Duration::from_millis(stick::DELAY_MS)));
        if let Some(dir) = direction {
            if self.repeat.is_none() {
                self.travel(dir);
                return Effect::Draw;
            }
        }
        Effect::Ignore
    }
    pub fn tick(&mut self, now: Instant) -> Effect {
        if self.repeat.is_none() {
            if let Some((dir, next)) = self.analog {
                if now >= next {
                    self.analog = Some((dir, now + Duration::from_millis(stick::INTERVAL_MS)));
                    self.travel(dir);
                    return Effect::Draw;
                }
            }
        }
        let Some((key,next))=self.repeat else {return Effect::Ignore;};
        if now<next {return Effect::Ignore;}
        self.repeat=Some((key,now+Duration::from_millis(if key==Key::Delete {90} else {65})));
        self.activate(key)
    }
}
