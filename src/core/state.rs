use std::collections::VecDeque;

pub const MAX_UNDO: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub api_model: &'static str,
}

pub const MODELS: [ModelSpec; 3] = [
    ModelSpec {
        id: "haiku",
        label: "Haiku 4.5",
        api_model: "claude-haiku-4-5-20251001",
    },
    ModelSpec {
        id: "sonnet",
        label: "Sonnet 4.5",
        api_model: "claude-sonnet-4-5-20250929",
    },
    ModelSpec {
        id: "opus",
        label: "Opus 4.6",
        api_model: "claude-opus-4-6",
    },
];

pub const DEFAULT_MODEL_INDEX: usize = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RewriteAction {
    Improve,
    Bulletify,
    Humanize,
}

impl RewriteAction {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "improve" => Some(Self::Improve),
            "bulletify" => Some(Self::Bulletify),
            "humanize" => Some(Self::Humanize),
            _ => None,
        }
    }

    pub fn status_label(self) -> &'static str {
        match self {
            Self::Improve => "Improving...",
            Self::Bulletify => "Bulletifying...",
            Self::Humanize => "Humanizing...",
        }
    }

    pub fn prompt_filename(self) -> &'static str {
        match self {
            Self::Improve => "improve.txt",
            Self::Bulletify => "bulletify.txt",
            Self::Humanize => "humanize.txt",
        }
    }
}

pub fn model_index_by_id(id: &str) -> Option<usize> {
    MODELS
        .iter()
        .position(|m| m.id.eq_ignore_ascii_case(id.trim()))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UndoStack {
    entries: VecDeque<String>,
}

impl UndoStack {
    pub fn new() -> Self {
        Self {
            entries: VecDeque::with_capacity(MAX_UNDO),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn push(&mut self, text: impl Into<String>) {
        if self.entries.len() == MAX_UNDO {
            self.entries.pop_front();
        }
        self.entries.push_back(text.into());
    }

    pub fn pop(&mut self) -> Option<String> {
        self.entries.pop_back()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Normalize bare `\n` to `\r\n` for Win32 EDIT controls without doubling existing `\r\n`.
pub fn normalize_crlf(text: &str) -> String {
    #[cfg(feature = "break-invariant")]
    {
        return text.replace('\n', "\r\n");
    }
    #[cfg(not(feature = "break-invariant"))]
    {
        let mut out = String::with_capacity(text.len());
        let bytes = text.as_bytes();
        for (i, ch) in text.char_indices() {
            if ch == '\n' && (i == 0 || bytes[i - 1] != b'\r') {
                out.push('\r');
            }
            out.push(ch);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_stack_enforces_capacity_and_lifo() {
        let mut stack = UndoStack::new();
        for i in 0..15 {
            stack.push(format!("v{i}"));
        }
        assert_eq!(stack.len(), MAX_UNDO);
        assert_eq!(stack.pop().as_deref(), Some("v14"));
        for _ in 0..8 {
            assert!(stack.pop().is_some());
        }
        assert_eq!(stack.pop().as_deref(), Some("v5"));
        assert_eq!(stack.pop(), None);
    }

    #[test]
    fn normalize_crlf_is_idempotent() {
        let mixed = "a\nb\r\nc\n\nd";
        let once = normalize_crlf(mixed);
        assert_eq!(once, "a\r\nb\r\nc\r\n\r\nd");
        assert_eq!(normalize_crlf(&once), once);
    }
}
