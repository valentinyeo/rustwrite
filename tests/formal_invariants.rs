use proptest::prelude::*;

use zigwrite_rs::core::api::{build_request_body, extract_response_text, is_retriable_status};
use zigwrite_rs::core::config::{ApiKey, AppConfig};
use zigwrite_rs::core::state::{normalize_crlf, UndoStack, MAX_UNDO, MODELS};

#[test]
fn retriable_status_codes_match_contract() {
    for code in [429u16, 500, 502, 503, 529] {
        assert!(is_retriable_status(code));
    }
    for code in [200u16, 400, 401, 403, 404] {
        assert!(!is_retriable_status(code));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn crlf_normalization_eliminates_bare_lf_and_is_idempotent(input in "(.|\r|\n){0,128}") {
        let once = normalize_crlf(&input);
        let bytes = once.as_bytes();
        for (i, &b) in bytes.iter().enumerate() {
            if b == b'\n' {
                prop_assert!(i > 0 && bytes[i - 1] == b'\r', "bare LF remained at index {i}");
            }
        }
        let twice = normalize_crlf(&once);
        prop_assert_eq!(once, twice);
    }

    #[test]
    fn undo_stack_never_exceeds_capacity_and_preserves_lifo(
        ops in prop::collection::vec((any::<bool>(), ".{0,32}"), 1..40),
    ) {
        let mut stack = UndoStack::new();
        let mut model: Vec<String> = Vec::new();
        for (is_push, text) in ops {
            if is_push {
                stack.push(text.clone());
                if model.len() == MAX_UNDO {
                    model.remove(0);
                }
                model.push(text);
            } else {
                prop_assert_eq!(stack.pop(), model.pop());
            }
            prop_assert!(stack.len() <= MAX_UNDO);
            prop_assert_eq!(stack.len(), model.len());
        }
    }

    #[test]
    fn request_json_and_response_parser_round_trip(
        prompt in ".{0,64}",
        user_text in ".{0,128}",
        reply in ".{1,128}",
        model_idx in 0usize..3usize,
    ) {
        let req_str = build_request_body(MODELS[model_idx].api_model, &prompt, &user_text);
        let v: serde_json::Value = serde_json::from_str(&req_str).unwrap();
        prop_assert_eq!(v["model"].as_str(), Some(MODELS[model_idx].api_model));
        prop_assert_eq!(v["system"].as_str(), Some(prompt.as_str()));
        prop_assert_eq!(v["messages"][0]["content"].as_str(), Some(user_text.as_str()));

        let mock_resp = serde_json::json!({
            "id": "msg_test",
            "content": [{"type": "text", "text": reply}]
        })
        .to_string();
        prop_assert_eq!(extract_response_text(&mock_resp).unwrap(), reply);
    }

    #[test]
    fn config_parser_never_panics_and_api_key_debug_is_redacted(
        raw in ".{0,128}",
        secret in "[a-zA-Z0-9_-]{8,48}",
    ) {
        let _ = AppConfig::parse_json(&raw);
        let key = ApiKey::new(&secret).unwrap();
        let dbg = format!("{key:?}");
        prop_assert!(!dbg.contains(&secret));
    }
}
