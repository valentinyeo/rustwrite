use std::env;
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::core::config::ApiKey;

pub const DEFAULT_BASE_URL: &str = "https://api.anthropic.com";
pub const ANTHROPIC_VERSION: &str = "2023-06-01";
pub const MAX_TOKENS: u32 = 4096;
pub const MAX_RETRIES: usize = 3;

#[derive(Debug, Clone, Serialize)]
pub struct MessageItem<'a> {
    pub role: &'a str,
    pub content: &'a str,
}

#[derive(Debug, Clone, Serialize)]
pub struct MessagesRequest<'a> {
    pub model: &'a str,
    pub max_tokens: u32,
    pub system: &'a str,
    pub messages: [MessageItem<'a>; 1],
}

#[derive(Debug, Deserialize)]
struct ContentBlock {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MessagesResponse {
    content: Vec<ContentBlock>,
}

pub fn resolve_base_url() -> String {
    env::var("ANTHROPIC_BASE_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_string())
}

pub fn build_request_body(model: &str, system_prompt: &str, user_text: &str) -> String {
    let req = MessagesRequest {
        model,
        max_tokens: MAX_TOKENS,
        system: system_prompt,
        messages: [MessageItem {
            role: "user",
            content: user_text,
        }],
    };
    serde_json::to_string(&req).unwrap_or_else(|_| "{}".to_string())
}

pub fn extract_response_text(raw_json: &str) -> Result<String, String> {
    let parsed: MessagesResponse =
        serde_json::from_str(raw_json).map_err(|e| format!("parse error: {e}"))?;
    let mut parts: Vec<&str> = Vec::new();
    for block in &parsed.content {
        if block.kind == "text" {
            if let Some(t) = block.text.as_deref() {
                parts.push(t);
            }
        }
    }
    if parts.is_empty() {
        return Err("empty response content".to_string());
    }
    Ok(parts.join("\n"))
}

pub fn is_retriable_status(status: u16) -> bool {
    matches!(status, 429 | 500 | 502 | 503 | 529)
}

pub fn retry_delay_ms(attempt: usize) -> u64 {
    if attempt == 0 {
        2_000
    } else {
        4_000
    }
}

pub fn call_claude(
    base_url: &str,
    api_key: &ApiKey,
    model: &str,
    system_prompt: &str,
    user_text: &str,
) -> Result<String, String> {
    call_claude_with_delays(
        base_url,
        api_key,
        model,
        system_prompt,
        user_text,
        retry_delay_ms,
    )
}

pub fn call_claude_with_delays<F>(
    base_url: &str,
    api_key: &ApiKey,
    model: &str,
    system_prompt: &str,
    user_text: &str,
    delay_fn: F,
) -> Result<String, String>
where
    F: Fn(usize) -> u64,
{
    let endpoint = format!("{}/v1/messages", base_url.trim_end_matches('/'));
    let body = build_request_body(model, system_prompt, user_text);
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(60))
        .user_agent("ZigWrite/0.2")
        .build();

    let mut last_err = "API overloaded".to_string();
    for attempt in 0..MAX_RETRIES {
        let resp = agent
            .post(&endpoint)
            .set("content-type", "application/json")
            .set("anthropic-version", ANTHROPIC_VERSION)
            .set("x-api-key", api_key.expose())
            .send_string(&body);

        match resp {
            Ok(ok) => {
                let raw = ok
                    .into_string()
                    .map_err(|e| format!("read response failed: {e}"))?;
                return extract_response_text(&raw);
            }
            Err(ureq::Error::Status(code, _)) => {
                if is_retriable_status(code) {
                    last_err = format!("API rate limited/overloaded (HTTP {code})");
                    if attempt + 1 < MAX_RETRIES {
                        let ms = delay_fn(attempt);
                        if ms > 0 {
                            thread::sleep(Duration::from_millis(ms));
                        }
                        continue;
                    }
                    return Err(last_err);
                }
                return Err(format!("HTTP error {code}"));
            }
            Err(ureq::Error::Transport(e)) => {
                last_err = format!("transport error: {e}");
                if attempt + 1 < MAX_RETRIES {
                    let ms = delay_fn(attempt);
                    if ms > 0 {
                        thread::sleep(Duration::from_millis(ms));
                    }
                    continue;
                }
            }
        }
    }
    Err(last_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_json_and_extracts_text_blocks() {
        let body = build_request_body("claude-sonnet-4-5-20250929", "sys \"prompt\"", "hi\nthere");
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["model"], "claude-sonnet-4-5-20250929");
        assert_eq!(v["max_tokens"], MAX_TOKENS);
        assert_eq!(v["messages"][0]["content"], "hi\nthere");

        let resp = r#"{"id":"msg_1","content":[{"type":"text","text":"Hello, world!"}]}"#;
        assert_eq!(extract_response_text(resp).unwrap(), "Hello, world!");
    }
}
