use serde_json::Value;

use super::nullable::{is_nullable, without_null};

pub fn offer_plainly(schema: &mut Value) {
    let mut optional = Vec::new();
    let inputs = schema.get_mut("properties").and_then(Value::as_object_mut);
    for (name, rules) in inputs.into_iter().flatten() {
        if value_when_left_out(rules).is_some() {
            optional.push(name.clone());
        }
        if is_nullable(rules) {
            without_null(rules);
        }
    }
    if let Some(required) = schema.get_mut("required").and_then(Value::as_array_mut) {
        required.retain(|name| !optional.iter().any(|optional| name == optional));
    }
}

fn value_when_left_out(rules: &Value) -> Option<Value> {
    let default = rules.get("default").cloned();
    default.or_else(|| is_nullable(rules).then_some(Value::Null))
}

pub fn check(schema: &Value, inputs: Value) -> Result<Value, String> {
    let Value::Object(mut inputs) = inputs else {
        return Err("the inputs must be a JSON object".into());
    };
    let required = schema["required"].as_array();
    let is_required = |name: &str| required.is_some_and(|names| names.iter().any(|n| n == name));
    for (name, rules) in schema["properties"].as_object().into_iter().flatten() {
        let is_optional = rules.get("default").is_some() || !is_required(name);
        let left_out = is_optional && inputs.get(name).is_some_and(Value::is_null);
        if left_out && !is_nullable(rules) {
            inputs.remove(name);
        }
        let read = match inputs.get(name) {
            Some(value) => read_from_text(value, rules),
            None => value_when_left_out(rules),
        };
        if let Some(read) = read {
            inputs.insert(name.clone(), read);
        }
    }
    let inputs = Value::Object(inputs);
    let wrong: Vec<_> = jsonschema::validator_for(schema)
        .map_err(|error| error.to_string())?
        .iter_errors(&inputs)
        .map(|error| match error.instance_path().as_str() {
            "" => error.to_string(),
            place => format!("{}: {error}", place.trim_start_matches('/')),
        })
        .collect();
    if wrong.is_empty() {
        Ok(inputs)
    } else {
        Err(wrong.join("; "))
    }
}

fn read_from_text(value: &Value, rules: &Value) -> Option<Value> {
    let text = value.as_str()?;
    let rules = jsonschema::validator_for(rules).ok()?;
    if rules.is_valid(value) {
        return None;
    }
    let read = serde_json::from_str(text).ok()?;
    rules.is_valid(&read).then_some(read)
}
