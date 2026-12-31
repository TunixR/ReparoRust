use serde_json::{Map, Value, json};

use crate::tools::hooks::inputs;

pub fn alter(
    variables: &mut Map<String, Value>,
    name: &str,
    value: Value,
) -> Result<Value, String> {
    let Some(held) = variables.get_mut(name) else {
        let names: Vec<_> = variables.keys().map(|name| format!("`{name}`")).collect();
        return Err(format!(
            "the Recovery has no Variable `{name}`. It has: {}",
            names.join(", ")
        ));
    };
    let schema = json!({"properties": {name: rules_of(held)}, "required": [name]});
    let mut checked = inputs::check(&schema, json!({name: value}))?;
    *held = match (&*held, checked[name].take()) {
        (Value::Number(held), value) if held.is_f64() => value.as_f64().into(),
        (Value::Number(_), value) if value.is_f64() => {
            return Err(format!("{name}: write {value} without decimals"));
        }
        (_, value) => value,
    };
    Ok(held.clone())
}

fn rules_of(held: &Value) -> Value {
    let name = match held {
        Value::Null => return json!({}),
        Value::Bool(_) => "boolean",
        Value::Number(number) if number.is_f64() => "number",
        Value::Number(_) => "integer",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    };
    json!({"type": name})
}
