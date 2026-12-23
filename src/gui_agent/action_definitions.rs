use std::collections::HashSet;

use laravel::db;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const RESERVED_NAMES: [&str; 4] = ["finished", "alter_variable", "set_continuation", "wait"];
const LONGEST_NAME: usize = 64;
const PROPERTY_TYPES: [&str; 6] = ["string", "integer", "number", "boolean", "array", "object"];

#[derive(Clone, Debug, Deserialize, Serialize, db::Json)]
#[serde(deny_unknown_fields)]
pub struct RecoveryActionDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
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
    let well_formed = (1..=LONGEST_NAME).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !well_formed {
        return Err(format!(
            "the name must be 1 to {LONGEST_NAME} letters, digits, `_` or `-`"
        ));
    }
    if RESERVED_NAMES.contains(&name) {
        return Err("the name is one of the backend's own tools".into());
    }
    if !seen.insert(name) {
        return Err("another definition has the same name".into());
    }
    check_closed_object(&definition.input_schema, "input_schema")
}

fn check_closed_object(schema: &Value, path: &str) -> Result<(), String> {
    let schema = keywords(
        schema,
        path,
        &[
            "type",
            "description",
            "properties",
            "required",
            "additionalProperties",
        ],
    )?;
    if schema.get("type") != Some(&Value::from("object")) {
        return Err(format!("{path} must have `type` \"object\""));
    }
    if schema.get("additionalProperties") != Some(&Value::Bool(false)) {
        return Err(format!("{path} must set `additionalProperties` to false"));
    }
    let empty = Map::new();
    let properties = match schema.get("properties") {
        None => &empty,
        Some(Value::Object(properties)) => properties,
        Some(_) => return Err(format!("{path}.properties must be an object")),
    };
    check_required(schema.get("required"), properties, path)?;
    for (name, property) in properties {
        check_property(property, &format!("{path}.properties.{name}"))?;
    }
    Ok(())
}

fn check_required(
    required: Option<&Value>,
    properties: &Map<String, Value>,
    path: &str,
) -> Result<(), String> {
    let Some(required) = required else {
        return Ok(());
    };
    let names = required
        .as_array()
        .filter(|names| names.iter().all(Value::is_string))
        .ok_or_else(|| format!("{path}.required must be a list of property names"))?;
    match names
        .iter()
        .filter_map(Value::as_str)
        .find(|name| !properties.contains_key(*name))
    {
        Some(name) => Err(format!(
            "{path}.required names `{name}`, which isn't a property"
        )),
        None => Ok(()),
    }
}

fn check_property(schema: &Value, path: &str) -> Result<(), String> {
    let kind = schema
        .get("type")
        .and_then(Value::as_str)
        .filter(|kind| PROPERTY_TYPES.contains(kind))
        .ok_or_else(|| {
            format!(
                "{path} must state one `type` of its own: {}",
                PROPERTY_TYPES.join(", ")
            )
        })?;
    match kind {
        "object" if schema.get("format").is_some() => check_point(schema, path),
        "object" => check_closed_object(schema, path),
        "array" => {
            let schema = keywords(schema, path, &["type", "description", "items"])?;
            let items = schema
                .get("items")
                .ok_or_else(|| format!("{path} must have `items`"))?;
            check_property(items, &format!("{path}.items"))
        }
        _ => check_scalar(schema, path),
    }
}

fn check_point(schema: &Value, path: &str) -> Result<(), String> {
    let schema = keywords(schema, path, &["type", "format", "description"])?;
    if schema.get("format") != Some(&Value::from("point")) {
        return Err(format!("{path} has a `format` other than \"point\""));
    }
    Ok(())
}

fn check_scalar(schema: &Value, path: &str) -> Result<(), String> {
    let schema = keywords(schema, path, &["type", "description", "enum"])?;
    match schema.get("enum") {
        Some(Value::Array(values)) if values.is_empty() => {
            Err(format!("{path}.enum must list at least one value"))
        }
        None | Some(Value::Array(_)) => Ok(()),
        Some(_) => Err(format!("{path}.enum must be a list")),
    }
}

fn keywords<'a>(
    schema: &'a Value,
    path: &str,
    allowed: &[&str],
) -> Result<&'a Map<String, Value>, String> {
    let schema = schema
        .as_object()
        .ok_or_else(|| format!("{path} must be a JSON Schema object"))?;
    match schema
        .keys()
        .find(|keyword| !allowed.contains(&keyword.as_str()))
    {
        Some(keyword) => Err(format!("{path} uses `{keyword}`, which isn't allowed here")),
        None => Ok(schema),
    }
}
