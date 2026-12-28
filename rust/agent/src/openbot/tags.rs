//! Leading-block extraction adapted from OpenBot shared/reasoning-tags.json
//! and shared/reasoning-tags.ts. Copyright (c) 2026 CopilotKit, MIT.
//! The ChatEndpoint contract delivers a whole message. Keep only a borrowed
//! visible suffix, with no side channel for the private part of the reply.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tags {
    None,
    Think,
    Thought,
    Either,
}

impl Tags {
    pub(super) fn for_model(provider: &str, model: &str) -> Self {
        let name = model.rsplit('/').next().unwrap_or("").trim();
        if provider == "openbot" && (name.is_empty() || name.eq_ignore_ascii_case("auto")) {
            Self::Either
        } else if re!(r"(?i)^gemma-4").is_match(name) {
            Self::Thought
        } else if re!(r"(?i)deepseek-r1|^r1-|^qwq|^qwen3|^glm-4\.[5-9]|^minimax-m2").is_match(name)
        {
            Self::Think
        } else {
            Self::None
        }
    }

    fn accepts(self, name: &str) -> bool {
        matches!(self, Self::Think | Self::Either) && name.eq_ignore_ascii_case("think")
            || matches!(self, Self::Thought | Self::Either) && name.eq_ignore_ascii_case("thought")
    }

    /// One recorded tool-result response appends the same closing marker a
    /// second time. Only remove it after stripping a real leading block. Leave
    /// ordinary literals, paired examples and code fences byte-for-byte intact.
    fn public<'a>(visible: &'a str, stripped: Option<&str>) -> Option<&'a str> {
        let mut text = visible;
        if let (Some(tag), Some((body, tail))) = (stripped, visible.rsplit_once("</")) {
            if tail
                .strip_suffix('>')
                .is_some_and(|t| t.eq_ignore_ascii_case(tag))
                && !body.contains(['<', '\u{60}'])
                && !body.trim_end().ends_with([':', '：', '“', '「', '\'', '"'])
            {
                text = body.trim_end()
            }
        }
        (!text.is_empty()).then_some(text)
    }

    pub(super) fn answer(self, raw: &str) -> Option<&str> {
        let mut visible = raw.trim();
        if self == Self::None {
            return (!visible.is_empty()).then_some(visible);
        }
        // A leading block can be empty or repeated. If a malformed nested
        // marker closes too early, don't mistake the rest for a public answer.
        let mut stack: Vec<&str> = Vec::new();
        let mut stripped = None;
        loop {
            visible = visible.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
            let Some(marker) = visible.strip_prefix('<') else {
                return Self::public(visible, stripped);
            };
            let (marker, closing) = match marker.strip_prefix('/') {
                Some(rest) => (rest, true),
                None => (marker, false),
            };
            let end = marker
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(marker.len());
            let tag = &marker[..end];
            if !self.accepts(tag) {
                if stack.is_empty() {
                    // A literal comparison, quoted tag or ordinary markup.
                    return Some(visible);
                }
                visible = &marker[marker.find('<')?..];
                continue;
            }
            // No complete delimiter, unmatched end, or unterminated body.
            visible = marker[end..].trim_start().strip_prefix('>')?;
            if closing {
                if !stack.pop()?.eq_ignore_ascii_case(tag) {
                    return None;
                }
                if stack.is_empty() {
                    stripped = Some(tag);
                }
            } else {
                stack.push(tag);
            }
            if !stack.is_empty() {
                visible = &visible[visible.find('<')?..];
            }
        }
    }
}
