//! Masking and restoring the string values of a JSON document.
//!
//! Only string *values* are touched; keys, numbers, booleans and the shape of
//! the document are left as they are. Some keys never carry free text (model
//! names, roles, base64 media) and are skipped by name.

use serde_json::Value;

use crate::detect::Engine;
use crate::mask::Session;

/// Keys skipped by default when masking a request body.
pub const DEFAULT_SKIP_KEYS: &[&str] = &[
    "model",
    "role",
    "type",
    "id",
    "tool_call_id",
    "tool_use_id",
    "media_type",
    "mime_type",
    "mimeType",
    "data",
    "signature",
    "encrypted_content",
    "stop_reason",
    "finish_reason",
];

/// Visits every string value that is not under a skipped key.
fn walk_strings(v: &mut Value, skip: &[String], f: &mut dyn FnMut(&mut String)) {
    match v {
        Value::String(s) => {
            // Inline media (data URLs) is never text worth scanning.
            if !(s.starts_with("data:") && s.contains(";base64,")) {
                f(s);
            }
        }
        Value::Array(items) => {
            for item in items {
                walk_strings(item, skip, f);
            }
        }
        Value::Object(map) => {
            for (k, item) in map.iter_mut() {
                if item.is_string() && skip.iter().any(|s| s == k) {
                    continue;
                }
                walk_strings(item, skip, f);
            }
        }
        _ => {}
    }
}

/// Masks string values in place. Returns true if anything changed.
///
/// All strings (skipped ones included) are first passed to
/// [`Session::reserve`], so placeholder-shaped text already in the document
/// is never handed out again.
pub fn mask_value(v: &mut Value, engine: &Engine, session: &mut Session, skip: &[String]) -> bool {
    reserve_all(v, session);
    let mut changed = false;
    walk_strings(v, skip, &mut |s| {
        if let Some(m) = session.mask(engine, s) {
            *s = m;
            changed = true;
        }
    });
    changed
}

fn reserve_all(v: &Value, session: &mut Session) {
    match v {
        Value::String(s) => session.reserve(s),
        Value::Array(items) => items.iter().for_each(|i| reserve_all(i, session)),
        Value::Object(map) => map.values().for_each(|i| reserve_all(i, session)),
        _ => {}
    }
}

/// Restores placeholders in every string value. Returns the number of
/// placeholders replaced.
pub fn unmask_value(v: &mut Value, session: &Session) -> usize {
    let mut n = 0;
    walk_strings(v, &[], &mut |s| {
        if let Some((out, k)) = session.unmask(s) {
            *s = out;
            n += k;
        }
    });
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::Settings;
    use serde_json::json;

    fn skip() -> Vec<String> {
        DEFAULT_SKIP_KEYS.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn masks_only_text_values_and_keeps_shape() {
        let e = Engine::new(&Settings::default()).unwrap();
        let mut s = Session::new();
        let mut v = json!({
            "model": "gpt-4o",
            "temperature": 0.2,
            "messages": [
                {"role": "system", "content": "Be brief."},
                {"role": "user", "content": [
                    {"type": "text", "text": "TC 10000000146, mail ali@example.com"},
                    {"type": "image_url", "image_url": {"url": "data:image/png;base64,MTAwMDAwMDAxNDY="}}
                ]}
            ],
            "metadata": {"ali@example.com": 12345678901u64}
        });
        let before_keys = v["metadata"].clone();
        assert!(mask_value(&mut v, &e, &mut s, &skip()));
        assert_eq!(
            v["messages"][1]["content"][0]["text"],
            "TC <TCKN_1>, mail <EMAIL_1>"
        );
        assert_eq!(v["model"], "gpt-4o");
        assert_eq!(
            v["metadata"], before_keys,
            "keys and numbers are not touched"
        );
        assert!(v["messages"][1]["content"][1]["image_url"]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png"));
        let n = unmask_value(&mut v, &s);
        assert_eq!(n, 2);
        assert_eq!(
            v["messages"][1]["content"][0]["text"],
            "TC 10000000146, mail ali@example.com"
        );
    }

    #[test]
    fn numbers_survive_reserialisation_exactly() {
        let e = Engine::new(&Settings::default()).unwrap();
        let mut s = Session::new();
        let src = r#"{"a":1.000,"b":12345678901234567890123,"c":-0.0,"t":"ali@example.com","k":[true,null]}"#;
        let mut v: Value = serde_json::from_str(src).unwrap();
        mask_value(&mut v, &e, &mut s, &skip());
        unmask_value(&mut v, &s);
        assert_eq!(serde_json::to_string(&v).unwrap(), src);
    }

    #[test]
    fn key_order_is_preserved() {
        let src = r#"{"z":"a@example.com","a":1,"m":{"y":2,"b":"x"}}"#;
        let e = Engine::new(&Settings::default()).unwrap();
        let mut s = Session::new();
        let mut v: Value = serde_json::from_str(src).unwrap();
        mask_value(&mut v, &e, &mut s, &skip());
        assert_eq!(
            serde_json::to_string(&v).unwrap(),
            r#"{"z":"<EMAIL_1>","a":1,"m":{"y":2,"b":"x"}}"#
        );
    }
}
