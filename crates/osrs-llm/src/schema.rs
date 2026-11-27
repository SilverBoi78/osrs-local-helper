//! Checking tool arguments against the tool's JSON schema.
//!
//! Small models get arguments slightly wrong in predictable ways: a number
//! sent as a string, `"5m"` for five million, `null` for "not given". Those
//! are fixed up here. Anything else (a missing required field, a value not in
//! the allowed list, the wrong type) is an error the model gets one chance to
//! correct. Only the parts of JSON Schema the tools use are supported:
//! `type`, `properties`, `required`, `enum`, `minimum`, `maximum`.

use serde_json::{Map, Value};

/// Validate `args` against `schema`, returning the cleaned-up arguments or a
/// message for the model explaining what to fix.
pub fn validate(schema: &Value, args: Value) -> Result<Value, String> {
    let args = match args {
        Value::Null => Value::Object(Map::new()),
        // Some models double-encode: the arguments are a JSON string.
        Value::String(s) if s.trim().is_empty() => Value::Object(Map::new()),
        Value::String(s) => {
            serde_json::from_str(&s).map_err(|_| "arguments must be a JSON object".to_string())?
        }
        other => other,
    };
    let Value::Object(mut args) = args else {
        return Err("arguments must be a JSON object".into());
    };
    let props = schema
        .get("properties")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    // Drop nulls and fields the tool doesn't know about: they carry no
    // information, and rejecting them just costs a retry.
    args.retain(|key, value| !value.is_null() && props.contains_key(key));

    for key in schema
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let missing = match args.get(key) {
            None => true,
            Some(Value::String(s)) => s.trim().is_empty(),
            Some(_) => false,
        };
        if missing {
            return Err(format!("missing required argument \"{key}\""));
        }
    }

    for (key, value) in args.iter_mut() {
        let prop = &props[key];
        *value = check_value(key, prop, value.take())?;
    }
    Ok(Value::Object(args))
}

fn check_value(key: &str, prop: &Value, value: Value) -> Result<Value, String> {
    let kind = prop.get("type").and_then(Value::as_str).unwrap_or("");
    let value = match kind {
        "string" => match value {
            Value::String(s) => Value::String(s.trim().to_string()),
            Value::Number(n) => Value::String(n.to_string()),
            Value::Bool(b) => Value::String(b.to_string()),
            _ => return Err(format!("\"{key}\" must be a string")),
        },
        "integer" | "number" => {
            let n = match &value {
                Value::Number(n) => n.as_f64(),
                Value::String(s) => parse_amount(s),
                _ => None,
            }
            .ok_or_else(|| format!("\"{key}\" must be a number"))?;
            if let Some(min) = prop.get("minimum").and_then(Value::as_f64)
                && n < min
            {
                return Err(format!("\"{key}\" must be at least {min}"));
            }
            if let Some(max) = prop.get("maximum").and_then(Value::as_f64)
                && n > max
            {
                return Err(format!("\"{key}\" must be at most {max}"));
            }
            if kind == "integer" {
                Value::from(n.round() as i64)
            } else {
                Value::from(n)
            }
        }
        "boolean" => match &value {
            Value::Bool(_) => value,
            Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
                "true" | "yes" | "1" => Value::Bool(true),
                "false" | "no" | "0" => Value::Bool(false),
                _ => return Err(format!("\"{key}\" must be true or false")),
            },
            Value::Number(n) => Value::Bool(n.as_f64() != Some(0.0)),
            _ => return Err(format!("\"{key}\" must be true or false")),
        },
        _ => value,
    };

    if let Some(allowed) = prop.get("enum").and_then(Value::as_array) {
        // Match case-insensitively, then use the schema's spelling.
        let found = allowed.iter().find(|a| match (a, &value) {
            (Value::String(a), Value::String(v)) => a.eq_ignore_ascii_case(v),
            (a, v) => *a == v,
        });
        match found {
            Some(a) => return Ok(a.clone()),
            None => {
                let options: Vec<String> = allowed.iter().map(Value::to_string).collect();
                return Err(format!("\"{key}\" must be one of {}", options.join(", ")));
            }
        }
    }
    Ok(value)
}

/// Parse a number the way players write GP: `5000000`, `5,000,000`, `5m`,
/// `1.5M`, `250k`, `2b`.
pub fn parse_amount(text: &str) -> Option<f64> {
    let t = text
        .trim()
        .to_ascii_lowercase()
        .replace([',', '_', ' '], "");
    let t = t.strip_suffix("gp").unwrap_or(&t);
    let (digits, scale) = match t.chars().last()? {
        'k' => (&t[..t.len() - 1], 1e3),
        'm' => (&t[..t.len() - 1], 1e6),
        'b' => (&t[..t.len() - 1], 1e9),
        _ => (t, 1.0),
    };
    let n: f64 = digits.parse().ok()?;
    n.is_finite().then_some(n * scale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "item": {"type": "string"},
                "min_gp_per_hour": {"type": "integer", "minimum": 0},
                "afk": {"type": "boolean"},
                "category": {"type": "string", "enum": ["Combat", "Skilling"]},
                "limit": {"type": "integer", "minimum": 1, "maximum": 10}
            },
            "required": ["item"]
        })
    }

    #[test]
    fn fixes_common_slips() {
        let out = validate(
            &schema(),
            json!({"item": " whip ", "min_gp_per_hour": "1.5m", "afk": "yes",
                   "category": "combat", "extra": 1, "limit": null}),
        )
        .unwrap();
        assert_eq!(
            out,
            json!({"item": "whip", "min_gp_per_hour": 1_500_000, "afk": true, "category": "Combat"})
        );
    }

    #[test]
    fn accepts_double_encoded_and_empty() {
        let out = validate(&schema(), json!("{\"item\":\"whip\"}")).unwrap();
        assert_eq!(out, json!({"item": "whip"}));
        let no_required = json!({"type": "object", "properties": {}});
        assert_eq!(validate(&no_required, json!(null)).unwrap(), json!({}));
        assert_eq!(validate(&no_required, json!("")).unwrap(), json!({}));
    }

    #[test]
    fn reports_real_mistakes() {
        assert!(validate(&schema(), json!({})).unwrap_err().contains("item"));
        assert!(validate(&schema(), json!({"item": ""})).is_err());
        assert!(
            validate(&schema(), json!({"item": "x", "category": "Bossing"}))
                .unwrap_err()
                .contains("one of")
        );
        assert!(validate(&schema(), json!({"item": "x", "limit": 50})).is_err());
        assert!(validate(&schema(), json!({"item": "x", "afk": "maybe"})).is_err());
        assert!(validate(&schema(), json!([1, 2])).is_err());
    }

    #[test]
    fn amounts() {
        assert_eq!(parse_amount("5,000,000"), Some(5e6));
        assert_eq!(parse_amount("250k"), Some(250e3));
        assert_eq!(parse_amount("2B"), Some(2e9));
        assert_eq!(parse_amount("1.2m gp"), Some(1.2e6));
        assert_eq!(parse_amount("lots"), None);
    }
}
