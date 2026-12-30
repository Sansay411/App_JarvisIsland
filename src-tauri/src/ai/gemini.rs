//! Google Gemini with the user's own AI Studio key: one key for the chat
//! model (through Google's OpenAI-compatible endpoint), Gemini Live
//! (`voice/gemini_live.rs`) and models listing. The key lives in the
//! credential store as `JARVIS/gemini-key` and is only ever sent to
//! `generativelanguage.googleapis.com`.

use crate::store::secrets;

pub const ORIGIN: &str = "https://generativelanguage.googleapis.com";
/// OpenAI-compatible Chat Completions base of the Gemini API.
pub const OPENAI_BASE: &str = "https://generativelanguage.googleapis.com/v1beta/openai";
/// Native REST base (models).
pub const NATIVE_BASE: &str = "https://generativelanguage.googleapis.com/v1beta";

pub fn key() -> Option<String> {
    secrets::get(secrets::GEMINI_KEY)
        .ok()
        .flatten()
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
}

pub fn configured() -> bool {
    key().is_some()
}

/// Whether `base_url` is Google's Gemini API (so the Gemini key may go there).
pub fn is_gemini_url(base_url: &str) -> bool {
    super::origin_of(base_url) == ORIGIN
}

pub fn sanitize_tool_schema(schema: &serde_json::Value) -> serde_json::Value {
    use serde_json::{Map, Value};
    let Some(input) = schema.as_object() else {
        return Value::Object(Map::new());
    };
    let mut out = Map::new();
    for (key, value) in input {
        let clean = match key.as_str() {
            "type" | "description" | "enum" | "format" | "minItems" | "maxItems" => value.clone(),
            "properties" => {
                let Some(properties) = value.as_object() else {
                    continue;
                };
                Value::Object(
                    properties
                        .iter()
                        .map(|(name, spec)| (name.clone(), sanitize_tool_schema(spec)))
                        .collect(),
                )
            }
            "items" if value.is_object() => sanitize_tool_schema(value),
            "anyOf" => {
                let Some(variants) = value.as_array() else {
                    continue;
                };
                Value::Array(variants.iter().map(sanitize_tool_schema).collect())
            }
            _ => continue,
        };
        out.insert(key.clone(), clean);
    }
    if let (Some(properties), Some(required)) = (
        out.get("properties").and_then(Value::as_object),
        input.get("required").and_then(Value::as_array),
    ) {
        let mut names = Vec::new();
        for name in required {
            if name
                .as_str()
                .is_some_and(|name| properties.contains_key(name))
                && !names.contains(name)
            {
                names.push(name.clone());
            }
        }
        if !names.is_empty() {
            out.insert("required".into(), Value::Array(names));
        }
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_removes_unknown_requirements_but_keeps_property_names() {
        let schema = serde_json::json!({"type": "object", "$ref": "#/defs/x", "properties": {
            "title": {"type": "string", "pattern": "a+"},
            "default": {"type": "number"}
        }, "required": ["title", "missing", "default", "title"]});
        assert_eq!(
            sanitize_tool_schema(&schema),
            serde_json::json!({"type": "object",
                "properties": {"title": {"type": "string"}, "default": {"type": "number"}},
                "required": ["title", "default"]
            })
        );
    }

    #[test]
    fn only_google_origin_is_gemini() {
        assert!(is_gemini_url(
            "https://generativelanguage.googleapis.com/v1beta/openai"
        ));
        assert!(is_gemini_url(
            "https://generativelanguage.googleapis.com/v1beta/openai/"
        ));
        assert!(!is_gemini_url(
            "https://generativelanguage.googleapis.com.evil.io/v1beta/openai"
        ));
        assert!(!is_gemini_url(
            "http://generativelanguage.googleapis.com/v1beta/openai"
        ));
        assert!(!is_gemini_url("https://api.openai.com/v1"));
    }

    /// Dev helper: store a key from the environment in the credential store,
    /// `JARVIS_GEMINI_KEY=… cargo test --lib save_gemini_key -- --ignored`.
    #[test]
    #[ignore]
    fn save_gemini_key() {
        let k = std::env::var("JARVIS_GEMINI_KEY").expect("JARVIS_GEMINI_KEY");
        secrets::set(secrets::GEMINI_KEY, k.trim()).unwrap();
        assert!(configured());
    }

    /// Two agent steps on the real API through our client: a tool call
    /// (its thought signature must travel back) and the final answer.
    /// `cargo test --lib gemini_agent_live -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn gemini_agent_live() {
        use crate::ai::types::{ChatMessage, Role, ToolSpec};
        let client = crate::ai::OpenAiCompatible::new(
            OPENAI_BASE.into(),
            key(),
            std::env::var("MODEL").unwrap_or_else(|_| "gemini-helium".into()),
            false,
            0.3,
        );
        let tools = vec![ToolSpec {
            name: "weather".into(),
            description: "Погода в городе".into(),
            parameters: serde_json::json!({"type":"object","properties":{"city":{"type":"string"}},"required":["city"]}),
        }];
        let cancel = tokio_util::sync::CancellationToken::new();
        let mut msgs = vec![ChatMessage::text(
            Role::User,
            "Какая погода в Алматы и Астане? Вызови инструмент для каждого города.",
        )];
        let first = client
            .complete(&msgs, &tools, &cancel, None, |_| {})
            .await
            .unwrap();
        println!(
            "calls: {:?}",
            first
                .message
                .tool_calls
                .iter()
                .map(|c| (&c.name, &c.arguments, c.extra.is_some()))
                .collect::<Vec<_>>()
        );
        assert!(!first.message.tool_calls.is_empty());
        assert!(
            first.message.tool_calls[0].extra.is_some(),
            "thought signature kept"
        );
        let calls = first.message.tool_calls.clone();
        msgs.push(first.message);
        for c in &calls {
            msgs.push(ChatMessage::tool_result(
                &c.id,
                if c.arguments.contains("Алмат") || c.arguments.contains("Almaty") {
                    "Солнечно, +5"
                } else {
                    "Снег, -12"
                },
            ));
        }
        let second = client
            .complete(&msgs, &tools, &cancel, None, |_| {})
            .await
            .unwrap();
        println!("answer: {}", second.message.joined_text());
        assert!(!second.message.joined_text().is_empty());
    }
}
