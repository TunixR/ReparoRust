use std::collections::HashSet;
use std::sync::LazyLock;

use jsonschema::Validator;
use laravel::db;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::grounding::Grounding;
use crate::tools::hooks::inputs;

const RESERVED_NAMES: [&str; 4] = ["finished", "alter_variable", "set_continuation", "wait"];
const LONGEST_NAME: usize = 64;

static INPUT_SCHEMA_RULES: LazyLock<Validator> = LazyLock::new(|| {
    let rules =
        serde_json::from_str(include_str!("input_schema.json")).expect("input_schema.json is JSON");
    jsonschema::validator_for(&rules).expect("input_schema.json is a JSON Schema")
});

#[derive(Clone, Debug, Deserialize, Serialize, db::Json)]
#[serde(deny_unknown_fields)]
pub struct RecoveryActionDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

impl RecoveryActionDefinition {
    pub fn schema_for_the_model(&self) -> Value {
        let mut schema = self.input_schema.clone();
        fill_in_points(&mut schema);
        schema
    }

    pub fn read_call(&self, inputs: Value, grounding: Option<Grounding>) -> Result<Value, String> {
        let mut inputs = inputs::check(&self.schema_for_the_model(), inputs)?;
        ground_points(&self.input_schema, &mut inputs, grounding)?;
        Ok(inputs)
    }
}

fn is_point(schema: &Value) -> bool {
    schema["format"] == "point"
}

fn fill_in_points(schema: &mut Value) {
    if is_point(schema) {
        let mut point = json!({
            "type": "object",
            "properties": {"x": {"type": "integer"}, "y": {"type": "integer"}},
            "required": ["x", "y"],
            "additionalProperties": false
        });
        if let Some(description) = schema.get("description") {
            point["description"] = description.clone();
        }
        *schema = point;
        return;
    }
    if let Some(items) = schema.get_mut("items") {
        fill_in_points(items);
    }
    if let Some(Value::Object(properties)) = schema.get_mut("properties") {
        properties.values_mut().for_each(fill_in_points);
    }
}

fn ground_points(
    schema: &Value,
    value: &mut Value,
    grounding: Option<Grounding>,
) -> Result<(), String> {
    if is_point(schema) {
        let grounding =
            grounding.ok_or("a point needs an image, and the latest Observation has none")?;
        let at = |axis| value[axis].as_f64().expect("a checked point has integers");
        let (x, y) = grounding.pixel(at("x"), at("y"))?;
        *value = json!({"x": x, "y": y});
        return Ok(());
    }
    match value {
        Value::Array(items) => {
            for item in items {
                ground_points(&schema["items"], item, grounding)?;
            }
        }
        Value::Object(inputs) => {
            for (name, input) in inputs {
                ground_points(&schema["properties"][name], input, grounding)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn check(definitions: &[RecoveryActionDefinition]) -> Result<(), String> {
    if definitions.is_empty() {
        return Err(
            "The Robot defines no Recovery action, so a Recovery could ask it for nothing".into(),
        );
    }
    let mut seen = HashSet::new();
    for definition in definitions {
        check_definition(definition, &mut seen)
            .map_err(|rule| format!("Recovery action definition `{}`: {rule}", definition.name))?;
    }
    Ok(())
}

fn check_definition<'a>(
    definition: &'a RecoveryActionDefinition,
    seen: &mut HashSet<&'a str>,
) -> Result<(), String> {
    let name = definition.name.as_str();
    let well_formed = !name.is_empty()
        && name.len() <= LONGEST_NAME
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !well_formed {
        return Err(format!(
            "the name must be 1 to {LONGEST_NAME} characters long, and contain only letters, numbers, and `_`/`-`"
        ));
    }
    if RESERVED_NAMES.contains(&name) {
        return Err("the name is one of the backend's own tools".into());
    }
    if !seen.insert(name) {
        return Err("another definition has the same name".into());
    }
    INPUT_SCHEMA_RULES
        .validate(&definition.input_schema)
        .map_err(|error| format!("input_schema{}: {error}", error.instance_path()))
}
