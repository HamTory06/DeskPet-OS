//! Two-set Korean composition. Cursor positions are byte offsets at grapheme boundaries.
use unicode_segmentation::UnicodeSegmentation;

const LEADS: &str = "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ";
const VOWELS: &str = "ㅏㅐㅑㅒㅓㅔㅕㅖㅗㅘㅙㅚㅛㅜㅝㅞㅟㅠㅡㅢㅣ";
const FINALS: &str = " ㄱㄲㄳㄴㄵㄶㄷㄹㄺㄻㄼㄽㄾㄿㅀㅁㅂㅄㅅㅆㅇㅈㅊㅋㅌㅍㅎ";
const PAIRS: &[(char, char, char)] = &[
    ('ㄱ', 'ㅅ', 'ㄳ'),
    ('ㄴ', 'ㅈ', 'ㄵ'),
    ('ㄴ', 'ㅎ', 'ㄶ'),
    ('ㄹ', 'ㄱ', 'ㄺ'),
    ('ㄹ', 'ㅁ', 'ㄻ'),
    ('ㄹ', 'ㅂ', 'ㄼ'),
    ('ㄹ', 'ㅅ', 'ㄽ'),
    ('ㄹ', 'ㅌ', 'ㄾ'),
    ('ㄹ', 'ㅍ', 'ㄿ'),
    ('ㄹ', 'ㅎ', 'ㅀ'),
    ('ㅂ', 'ㅅ', 'ㅄ'),
    ('ㅗ', 'ㅏ', 'ㅘ'),
    ('ㅗ', 'ㅐ', 'ㅙ'),
    ('ㅗ', 'ㅣ', 'ㅚ'),
    ('ㅜ', 'ㅓ', 'ㅝ'),
    ('ㅜ', 'ㅔ', 'ㅞ'),
    ('ㅜ', 'ㅣ', 'ㅟ'),
    ('ㅡ', 'ㅣ', 'ㅢ'),
];
pub const KO: [&str; 3] = [
    "ㅂㅈㄷㄱㅅㅛㅕㅑㅐㅔ",
    "ㅁㄴㅇㄹㅎㅗㅓㅏㅣ",
    "ㅋㅌㅊㅍㅠㅜㅡ",
];
pub const SHIFT: [&str; 3] = [
    "ㅃㅉㄸㄲㅆㅛㅕㅑㅒㅖ",
    "ㅁㄴㅇㄹㅎㅗㅓㅏㅣ",
    "ㅋㅌㅊㅍㅠㅜㅡ",
];
pub const EN: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];
pub const CAPS: [&str; 3] = ["QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"];
pub const SYMBOL: [&str; 3] = ["!@#$%^&*()", "[]{}<>/\\|~", "'\";:,?+=\u{0060}"];

fn parts(c: char) -> Option<(char, char, char)> {
    let n = (c as usize).checked_sub(0xac00)?;
    if n >= 11172 {
        return None;
    }
    Some((
        LEADS.chars().nth(n / 588)?,
        VOWELS.chars().nth(n / 28 % 21)?,
        FINALS.chars().nth(n % 28)?,
    ))
}
fn compose(l: char, v: char, t: char) -> char {
    let pos = |s: &str, c| s.chars().position(|x| x == c).unwrap_or(0) as u32;
    char::from_u32(0xac00 + pos(LEADS, l) * 588 + pos(VOWELS, v) * 28 + pos(FINALS, t)).unwrap()
}
fn split(c: char) -> Option<(char, char)> {
    PAIRS.iter().find(|x| x.2 == c).map(|x| (x.0, x.1))
}
fn pair(a: char, b: char) -> Option<char> {
    PAIRS.iter().find(|x| x.0 == a && x.1 == b).map(|x| x.2)
}
fn join(prev: char, c: char) -> String {
    if LEADS.contains(prev) && VOWELS.contains(c) {
        return compose(prev, c, ' ').into();
    }
    if let Some((l, v, t)) = parts(prev) {
        if t == ' ' {
            if FINALS.contains(c) && c != ' ' {
                return compose(l, v, c).into();
            }
            if let Some(b) = pair(v, c) {
                return compose(l, b, ' ').into();
            }
        } else if VOWELS.contains(c) {
            let (left, right) = split(t).unwrap_or((' ', t));
            return format!("{}{}", compose(l, v, left), compose(right, c, ' '));
        } else if let Some(b) = pair(t, c) {
            return compose(l, v, b).into();
        }
    } else if let Some(b) = pair(prev, c) {
        return b.into();
    }
    format!("{prev}{c}")
}
fn untype(c: char) -> String {
    if let Some((l, v, t)) = parts(c) {
        if t != ' ' {
            return compose(l, v, split(t).map(|x| x.0).unwrap_or(' ')).into();
        }
        if let Some((left, _)) = split(v) {
            return compose(l, left, ' ').into();
        }
        return l.into();
    }
    split(c).map(|x| x.0.into()).unwrap_or_default()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Korean,
    Latin,
    Symbols,
    Hiragana,
    Katakana,
    Pinyin,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Capability,
    Chat,
    Form(usize),
    Filter,
    Title,
    Lead,
    Duration,
    Ai(&'static str),
    Header(usize, bool),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Shift,
    Layout(Lang),
    Move(i8),
    All,
    Erase,
    Delete,
    Done,
    Paste,
    Copy,
    Candidate(usize),
    Page(i8),
}

pub struct Editor {
    pub target: Target,
    pub name: String,
    pub value: String,
    pub preedit: String,
    pub phonetic: crate::ime::Pinyin,
    pub secret: bool,
    pub limit: usize,
    pub lang: Lang,
    pub shift: bool,
    pub cursor: usize,
    pub anchor: usize,
    composing: bool,
}
impl Editor {
    pub fn new(
        target: Target,
        name: &str,
        value: &str,
        limit: usize,
        lang: Lang,
        secret: bool,
    ) -> Self {
        Self {
            target,
            name: name.to_owned(),
            value: value.to_owned(),
            preedit: String::new(),
            phonetic: Default::default(),
            secret,
            limit,
            lang,
            shift: false,
            cursor: value.len(),
            anchor: value.len(),
            composing: false,
        }
    }
    pub fn rows(&self) -> [&'static str; 3] {
        match self.lang {
            Lang::Korean => {
                if self.shift {
                    SHIFT
                } else {
                    KO
                }
            }
            Lang::Latin => {
                if self.shift {
                    CAPS
                } else {
                    EN
                }
            }
            Lang::Pinyin => EN,
            Lang::Hiragana | Lang::Katakana => KO,
            Lang::Symbols => SYMBOL,
        }
    }
    pub fn selection(&self) -> (usize, usize) {
        (self.cursor.min(self.anchor), self.cursor.max(self.anchor))
    }
    pub fn displayed(&self) -> String {
        if self.secret {
            "•".repeat(self.value.chars().count())
        } else {
            self.value.clone()
        }
    }
    pub fn shown_offset(&self, n: usize) -> usize {
        if self.secret {
            self.value[..n].chars().count() * '•'.len_utf8()
        } else {
            n
        }
    }
    pub fn copied(&self) -> Option<String> {
        if self.secret {
            return None;
        }
        let (a, b) = self.selection();
        (a < b).then(|| self.value[a..b].into())
    }
    pub fn place(&mut self, n: usize) {
        if n > self.value.len() || !self.value.is_char_boundary(n) {
            return;
        }
        self.cursor = n;
        self.anchor = n;
        self.composing = false;
        self.preedit.clear();
    }
    fn replace(&mut self, start: usize, end: usize, value: &str) -> bool {
        if self.value[..start].chars().count()
            + value.chars().count()
            + self.value[end..].chars().count()
            > self.limit
        {
            return false;
        }
        self.value.replace_range(start..end, value);
        self.place(start + value.len());
        true
    }
    pub fn insert(&mut self, text: &str) -> bool {
        if text.is_empty() {
            self.preedit.clear();
            return true;
        }
        if text.len() > self.limit * 4
            || text.chars().any(|c| {
                c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
        {
            return false;
        }
        let (a, b) = self.selection();
        self.replace(a, b, text)
    }
    fn before(&self, n: usize) -> usize {
        self.value[..n]
            .grapheme_indices(true)
            .next_back()
            .map(|(i, _)| i)
            .unwrap_or(0)
    }
    fn after(&self, n: usize) -> usize {
        self.value[n..]
            .graphemes(true)
            .next()
            .map(|s| n + s.len())
            .unwrap_or(n)
    }
    pub fn move_by(&mut self, d: i8, selecting: bool) {
        let (a, b) = self.selection();
        let pos = match d {
            -2 => 0,
            2 => self.value.len(),
            -1 if !selecting && a < b => a,
            1 if !selecting && a < b => b,
            -1 => self.before(self.cursor),
            _ => self.after(self.cursor),
        };
        let anchor = self.anchor;
        self.place(pos);
        if selecting {
            self.anchor = anchor
        }
    }
    pub fn perform(&mut self, key: Key) -> bool {
        let (a, b) = self.selection();
        match key {
            Key::Char(c) if self.lang == Lang::Pinyin && c.is_ascii_alphabetic() => {
                self.phonetic.insert(c);
                self.composing = false;
            }
            Key::Char(' ') if !self.phonetic.letters.is_empty() => {
                return self.perform(Key::Candidate(self.phonetic.page * 7))
            }
            Key::Candidate(index) => {
                let Some((s, _)) = self.phonetic.results.get(index) else {
                    return false;
                };
                if self.value[..a].chars().count()
                    + s.chars().count()
                    + self.value[b..].chars().count()
                    > self.limit
                {
                    return false;
                }
                let s = self.phonetic.selected(index).unwrap();
                return self.insert(&s);
            }
            Key::Page(delta) => {
                let end = self.phonetic.results.len().saturating_sub(1) / 7;
                self.phonetic.page =
                    (self.phonetic.page as i32 + delta as i32).clamp(0, end as i32) as usize;
            }
            Key::Erase if !self.phonetic.letters.is_empty() => self.phonetic.erase(),
            Key::Char(op @ ('小' | '゛' | '゜'))
                if matches!(self.lang, Lang::Hiragana | Lang::Katakana) =>
            {
                if a == 0 || a != b {
                    return true;
                }
                let start = self.before(a);
                if let Some(next) =
                    crate::ime::kana_change(self.value[start..a].chars().next().unwrap(), op)
                {
                    return self.replace(start, a, &next.to_string());
                }
            }
            Key::Char(ch) => {
                if !self.phonetic.letters.is_empty()
                    && !self.perform(Key::Candidate(self.phonetic.page * 7))
                {
                    return false;
                }
                if !self.phonetic.letters.is_empty() {
                    return false;
                }
                let (a, b) = self.selection();
                let korean =
                    self.lang == Lang::Korean && (LEADS.contains(ch) || VOWELS.contains(ch));
                let applied = if korean && self.composing && a == b && a > 0 {
                    let prev = self.before(a);
                    let old = self.value[prev..a].chars().next().unwrap();
                    self.replace(prev, a, &join(old, ch))
                } else {
                    self.insert(&ch.to_string())
                };
                self.shift = false;
                if applied {
                    self.composing = korean
                }
                return applied;
            }
            Key::Layout(l) => {
                self.lang = l;
                self.shift = false;
                self.composing = false;
                self.phonetic.clear();
            }
            Key::Shift => self.shift = !self.shift,
            Key::All => {
                self.anchor = 0;
                self.cursor = self.value.len();
                self.composing = false
            }
            Key::Move(d) => self.move_by(d, false),
            Key::Erase | Key::Delete if a != b => {
                self.replace(a, b, "");
            }
            Key::Erase if a > 0 => {
                let start = self.before(a);
                let replacement = if self.composing {
                    untype(self.value[start..a].chars().next().unwrap())
                } else {
                    String::new()
                };
                self.replace(start, a, &replacement);
                self.composing = !replacement.is_empty();
            }
            Key::Delete => {
                self.replace(a, self.after(a), "");
            }
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn editor() -> Editor {
        Editor::new(Target::Chat, "test", "", 12, Lang::Korean, false)
    }
    #[test]
    fn all_modern_korean_syllables_roundtrip() {
        let mut e = editor();
        for n in 0..11172 {
            let c = char::from_u32(0xac00 + n).unwrap();
            let (l, v, t) = parts(c).unwrap();
            let mut keys = vec![l];
            for ch in [v, t].into_iter().filter(|&c| c != ' ') {
                if let Some((a, b)) = split(ch) {
                    keys.extend([a, b])
                } else {
                    keys.push(ch)
                }
            }
            for key in &keys {
                assert!(e.perform(Key::Char(*key)))
            }
            assert_eq!(e.value, c.to_string());
            for _ in &keys {
                e.perform(Key::Erase);
            }
            assert!(e.value.is_empty());
        }
        assert_eq!(join('값', 'ㅣ'), "갑시");
        assert_eq!(join('앉', 'ㅏ'), "안자");
        assert_eq!(join('꽃', 'ㅣ'), "꼬치");
    }
    #[test]
    fn selection_ime_confidentiality_limit() {
        let mut e = editor();
        assert!(e.insert("한글🌷e\u{301}"));
        e.perform(Key::Erase);
        assert_eq!(e.value, "한글🌷");
        e.move_by(-1, true);
        assert_eq!(e.copied().unwrap(), "🌷");
        e.secret = true;
        assert!(e.copied().is_none());
        assert!(e.insert("A"));
        assert_eq!(e.displayed(), "•••");
        e.perform(Key::All);
        assert!(!e.insert("너무 긴 문자열은 수락하지 않아요."));
        assert_eq!(e.value, "한글A");
        assert!(e.insert("모모야"));
        assert!(!e.insert("\n"));
    }
}
