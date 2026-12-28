//! Locale changes apply on the next frame. Data strings never pass through a template evaluator.
use crate::model::{Json, Model};
use std::{collections::HashMap, sync::OnceLock};

type Table = HashMap<String, [String; 3]>;
static STRINGS: OnceLock<Table> = OnceLock::new();
fn table() -> &'static Table {
    STRINGS.get_or_init(|| {
        let mut base: Table = serde_json::from_str(include_str!("../locales/strings.json"))
            .expect("bundled UI translations");
        let extra: Table = serde_json::from_str(include_str!("../locales/controls.json"))
            .expect("bundled control translations");
        base.extend(extra);
        let errors: Table = serde_json::from_str(include_str!("../locales/service.json"))
            .expect("bundled service translations");
        base.extend(errors);
        base
    })
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locale {
    #[default]
    Ko,
    En,
    Ja,
    Zh,
}
pub const LANGUAGES: [(&str, &str); 4] = [
    ("ko", "한국어"),
    ("en", "English"),
    ("ja", "日本語"),
    ("zh-CN", "简体中文"),
];
impl Locale {
    pub fn language_input(self) -> crate::input::Lang {
        use crate::input::Lang;
        match self {
            Self::Ko => Lang::Korean,
            Self::En => Lang::Latin,
            Self::Ja => Lang::Hiragana,
            Self::Zh => Lang::Pinyin,
        }
    }
    pub fn from_tag(tag: &str) -> Self {
        match tag {
            "en" => Self::En,
            "ja" => Self::Ja,
            "zh-CN" => Self::Zh,
            _ => Self::Ko,
        }
    }
    pub fn tag(self) -> &'static str {
        LANGUAGES[self as usize].0
    }
    pub fn name(self) -> &'static str {
        LANGUAGES[self as usize].1
    }
    pub fn text(self, s: &str) -> &str {
        if self == Self::Ko || !s.chars().any(|c| matches!(c, '가'..='힣')) {
            return s;
        }
        table()
            .get(s)
            .map(|rows| rows[self as usize - 1].as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(s)
    }
    pub fn fill(self, key: &str, fields: &[&str]) -> String {
        let template = self.text(key);
        let mut out = String::with_capacity(template.len() + 16);
        let mut rest = template;
        while let Some((prefix, tail)) = rest.split_once('{') {
            out.push_str(prefix);
            if let Some((n, suffix)) = tail.split_once('}') {
                if let Some(field) = n.parse::<usize>().ok().and_then(|n| fields.get(n)) {
                    out.push_str(field);
                    rest = suffix;
                    continue;
                }
            }
            out.push('{');
            rest = tail;
        }
        out.push_str(rest);
        out
    }
}
impl Model {
    pub fn locale(&self) -> Locale {
        Locale::from_tag(self.config().txt("language"))
    }
    pub fn tr<'a>(&self, s: &'a str) -> &'a str {
        self.locale().text(s)
    }
    pub fn fill(&self, key: &str, args: &[&str]) -> String {
        self.locale().fill(key, args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_key_has_three_values_with_the_same_parameters() {
        let mut names: Vec<String> =
            serde_json::from_str(include_str!("../locales/keys.json")).unwrap();
        let controls: Table =
            serde_json::from_str(include_str!("../locales/controls.json")).unwrap();
        names.extend(controls.into_keys());
        let messages: Table =
            serde_json::from_str(include_str!("../locales/service.json")).unwrap();
        names.extend(messages.into_keys());
        let mut missing = vec![];
        for key in &names {
            let Some(row) = table().get(key) else {
                missing.push(key.as_str());
                continue;
            };
            for value in row {
                assert!(!value.trim().is_empty(), "empty translation of {key}");
                for n in 0..10 {
                    let code = format!("{{{n}}}");
                    assert_eq!(
                        key.matches(&code).count(),
                        value.matches(&code).count(),
                        "{key} -> {value}"
                    );
                }
            }
        }
        assert!(missing.is_empty(), "missing {missing:?}")
    }
    #[test]
    fn user_data_is_not_reinterpreted() {
        assert_eq!(
            Locale::En.fill("{0} 삭제", &["{1}"]),
            Locale::En.text("{0} 삭제").replace("{0}", "{1}")
        )
    }
}
