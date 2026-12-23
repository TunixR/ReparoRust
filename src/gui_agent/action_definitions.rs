use std::collections::HashSet;
use std::sync::LazyLock;

use jsonschema::Validator;
use laravel::db;
use serde::{Deserialize, Serialize};
use serde_json::Value;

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
