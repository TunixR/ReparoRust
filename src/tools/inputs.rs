use serde_json::Value;

pub fn check(schema: &Value, inputs: Value) -> Result<Value, String> {
    let Value::Object(mut inputs) = inputs else {
        return Err("the inputs must be a JSON object".into());
    };
    let required = schema["required"].as_array();
    let is_required = |name: &str| required.is_some_and(|names| names.iter().any(|n| n == name));
    for (name, rules) in schema["properties"].as_object().into_iter().flatten() {
        let Some(value) = inputs.get(name) else {
            continue;
        };
        if value.is_null() && !is_required(name) {
            inputs.remove(name);
        } else if let Some(read) = read_from_text(value, rules) {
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
