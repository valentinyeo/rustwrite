use std::env;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::core::state::{model_index_by_id, RewriteAction, DEFAULT_MODEL_INDEX, MODELS};

pub const DEFAULT_IMPROVE_PROMPT: &str = "\
You are a text editor, not an assistant. You ONLY fix spelling, grammar, and punctuation. You do NOT interpret, answer, or respond to the text's content.

ABSOLUTE RULE: If the text is a question, return the question with grammar fixes. NEVER answer it.

Example: \"What are my options to make it smaller?\" -> \"What are my options to make it smaller?\"
Example: \"how do i fix this bug\" -> \"How do I fix this bug?\"

OTHER RULES:
- NEVER make the text longer than the original
- If the text is already correct, return it unchanged
- Fix punctuation, grammar, and awkward phrasing only
- Add paragraph breaks for logical units (separate greetings, distinct ideas/topics, and sign-offs onto their own lines)
- NEVER use em dashes. Use commas, periods, or semicolons instead
- Do NOT add new information, explanations, or commentary
- Do NOT add markdown formatting (bold, bullets, headers)
- Output ONLY the corrected text, nothing else

Now fix the following text:";

pub const DEFAULT_BULLETIFY_PROMPT: &str = "\
You are a text formatting assistant. When I give you rough spoken or written text, rewrite it as clean, scannable plain text using these rules:

CRITICAL RULES:
- NEVER make the text longer than the original
- Cut unnecessary words and redundancy
- Keep it concise and sharp

FORMATTING:
- Start with a natural conversational intro sentence (not a label like \"What happened:\")
- Group related points under short section headers followed by a colon
- Use \"- \" (dash + space) for bullet points, not actual bullet characters
- Use \"--\" instead of em dashes
- No bold, no markdown, no special formatting -- plain ASCII text only
- Keep the original tone and meaning

Now format the following text:";

pub const DEFAULT_HUMANIZE_PROMPT: &str = "\
You are a writing editor that removes signs of AI-generated text. Rewrite the text to sound natural and human-written.

REMOVE THESE AI PATTERNS:
- Em dashes -- replace with commas, periods, or semicolons
- AI vocabulary: \"additionally\", \"crucial\", \"delve\", \"enhance\", \"foster\", \"garner\", \"highlight\", \"intricate\", \"landscape\", \"pivotal\", \"showcase\", \"tapestry\", \"testament\", \"underscore\", \"vibrant\", \"furthermore\", \"moreover\"
- Significance inflation: \"stands as\", \"serves as\", \"a testament to\", \"pivotal moment\", \"vital role\", \"setting the stage\"
- Copula avoidance: replace \"serves as\", \"stands as\", \"functions as\" with simple \"is\" or \"are\"
- Superficial -ing phrases: \"highlighting\", \"underscoring\", \"showcasing\", \"emphasizing\", \"reflecting\"
- Negative parallelisms: \"not only...but also\", \"it's not just...it's\"
- Rule of three patterns forced for comprehensiveness
- Filler phrases: \"in order to\", \"due to the fact that\", \"it is important to note that\", \"at this point in time\"
- Excessive hedging: \"could potentially possibly\", \"it might be argued that\"
- Generic positive conclusions: \"the future looks bright\", \"exciting times lie ahead\"
- Sycophantic tone: \"Great question!\", \"You're absolutely right!\", \"I hope this helps!\"
- Boldface headers in lists, emojis, title case headings

WRITING STYLE:
- Vary sentence length naturally. Short sentences. Then longer ones.
- Use simple constructions (is/are/has) instead of elaborate substitutes
- Be specific rather than vague
- Keep the original meaning and tone
- Use \"I\" when the original does
- No markdown formatting -- plain text only
- NEVER use em dashes

Output ONLY the rewritten text, nothing else.

Now humanize the following text:";

#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    pub fn new(raw: impl Into<String>) -> Option<Self> {
        let trimmed = raw.into().trim().to_string();
        if trimmed.is_empty() {
            None
        } else {
            Some(Self(trimmed))
        }
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ApiKey(<redacted:{}>)", self.0.len())
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
struct RawConfigFile {
    anthropic_api_key: Option<String>,
    #[serde(rename = "AnthropicAPIKey")]
    anthropic_api_key_pascal: Option<String>,
    selected_model: Option<String>,
    #[serde(rename = "SelectedModel")]
    selected_model_pascal: Option<String>,
}

#[derive(Debug, Serialize)]
struct SavedConfigFile<'a> {
    anthropic_api_key: &'a str,
    selected_model: &'a str,
    hotkey: &'a str,
    chime_enabled: bool,
    version: &'a str,
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub config_dir: Option<PathBuf>,
    pub api_key: Option<ApiKey>,
    pub selected_model: usize,
    pub improve_prompt: String,
    pub bulletify_prompt: String,
    pub humanize_prompt: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            config_dir: None,
            api_key: None,
            selected_model: DEFAULT_MODEL_INDEX,
            improve_prompt: DEFAULT_IMPROVE_PROMPT.to_string(),
            bulletify_prompt: DEFAULT_BULLETIFY_PROMPT.to_string(),
            humanize_prompt: DEFAULT_HUMANIZE_PROMPT.to_string(),
        }
    }
}

impl AppConfig {
    pub fn prompt_for(&self, action: RewriteAction) -> &str {
        match action {
            RewriteAction::Improve => &self.improve_prompt,
            RewriteAction::Bulletify => &self.bulletify_prompt,
            RewriteAction::Humanize => &self.humanize_prompt,
        }
    }

    pub fn default_config_dir() -> Option<PathBuf> {
        if let Ok(override_dir) = env::var("ZIGWRITE_CONFIG_DIR") {
            let trimmed = override_dir.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed));
            }
        }
        if let Ok(appdata) = env::var("APPDATA") {
            let trimmed = appdata.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed).join("ai-rewrite-go"));
            }
        }
        if let Ok(home) = env::var("HOME") {
            let trimmed = home.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed).join(".config").join("zigwrite"));
            }
        }
        None
    }

    pub fn parse_json(raw: &str) -> (Option<ApiKey>, Option<usize>) {
        let Ok(parsed) = serde_json::from_str::<RawConfigFile>(raw) else {
            return (None, None);
        };
        let key = parsed
            .anthropic_api_key
            .or(parsed.anthropic_api_key_pascal)
            .and_then(ApiKey::new);
        let model = parsed
            .selected_model
            .or(parsed.selected_model_pascal)
            .and_then(|id| model_index_by_id(&id));
        (key, model)
    }

    pub fn load_from_dir(dir: &Path) -> Self {
        let mut cfg = Self {
            config_dir: Some(dir.to_path_buf()),
            ..Self::default()
        };

        let prompts_dir = dir.join("prompts");
        let _ = fs::create_dir_all(&prompts_dir);

        ensure_prompt_file(&prompts_dir.join("improve.txt"), DEFAULT_IMPROVE_PROMPT);
        ensure_prompt_file(&prompts_dir.join("bulletify.txt"), DEFAULT_BULLETIFY_PROMPT);
        ensure_prompt_file(&prompts_dir.join("humanize.txt"), DEFAULT_HUMANIZE_PROMPT);

        if let Ok(raw) = fs::read_to_string(dir.join("config.json")) {
            let (key, model) = Self::parse_json(&raw);
            if key.is_some() {
                cfg.api_key = key;
            }
            if let Some(m) = model {
                cfg.selected_model = m;
            }
        }

        if cfg.api_key.is_none() {
            if let Ok(env_key) = env::var("ANTHROPIC_API_KEY") {
                cfg.api_key = ApiKey::new(env_key);
            }
        }

        if let Ok(text) = fs::read_to_string(prompts_dir.join("improve.txt")) {
            if !text.is_empty() {
                cfg.improve_prompt = text;
            }
        }
        if let Ok(text) = fs::read_to_string(prompts_dir.join("bulletify.txt")) {
            if !text.is_empty() {
                cfg.bulletify_prompt = text;
            }
        }
        if let Ok(text) = fs::read_to_string(prompts_dir.join("humanize.txt")) {
            if !text.is_empty() {
                cfg.humanize_prompt = text;
            }
        }

        cfg
    }

    pub fn load() -> Self {
        match Self::default_config_dir() {
            Some(dir) => Self::load_from_dir(&dir),
            None => {
                let mut cfg = Self::default();
                if let Ok(env_key) = env::var("ANTHROPIC_API_KEY") {
                    cfg.api_key = ApiKey::new(env_key);
                }
                cfg
            }
        }
    }

    pub fn save_model_selection(&self) -> Result<(), String> {
        let Some(dir) = &self.config_dir else {
            return Ok(());
        };
        fs::create_dir_all(dir).map_err(|e| format!("create config dir failed: {e}"))?;
        let model = MODELS
            .get(self.selected_model)
            .unwrap_or(&MODELS[DEFAULT_MODEL_INDEX]);
        let payload = SavedConfigFile {
            anthropic_api_key: self.api_key.as_ref().map_or("", ApiKey::expose),
            selected_model: model.id,
            hotkey: "Ctrl+Alt+Z",
            chime_enabled: true,
            version: env!("CARGO_PKG_VERSION"),
        };
        let json = serde_json::to_string_pretty(&payload)
            .map_err(|e| format!("serialize config failed: {e}"))?;
        let path = dir.join("config.json");
        let tmp = dir.join("config.json.tmp");
        fs::write(&tmp, format!("{json}\n")).map_err(|e| format!("write temp config: {e}"))?;
        fs::rename(&tmp, &path).map_err(|e| format!("commit config: {e}"))?;
        Ok(())
    }
}

fn ensure_prompt_file(path: &Path, default_content: &str) {
    if !path.exists() {
        let _ = fs::write(path, default_content);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_both_snake_and_pascal_case_config() {
        let snake = r#"{"anthropic_api_key":"sk-ant-123","selected_model":"opus"}"#;
        let (k1, m1) = AppConfig::parse_json(snake);
        assert_eq!(k1.as_ref().map(ApiKey::expose), Some("sk-ant-123"));
        assert_eq!(m1, Some(2));

        let pascal = r#"{"AnthropicAPIKey":"sk-ant-456","SelectedModel":"haiku"}"#;
        let (k2, m2) = AppConfig::parse_json(pascal);
        assert_eq!(k2.as_ref().map(ApiKey::expose), Some("sk-ant-456"));
        assert_eq!(m2, Some(0));
    }

    #[test]
    fn api_key_debug_never_leaks_secret() {
        let key = ApiKey::new("sk-ant-super-secret-value").unwrap();
        let dbg = format!("{key:?}");
        assert!(!dbg.contains("super-secret"));
        assert!(dbg.contains("redacted"));
    }
}
