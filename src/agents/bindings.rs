use laravel::Error;
use serde_json::{Map, Value};

use crate::models::{Recovery, Step};
use crate::recovery::inputs::RecoveryInputs;

const RECOVERY: &str = "recovery";

pub fn at_path<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.')
        .try_fold(value, |value, name| value.get(name))
}

pub struct Sources {
    recovery: Value,
    outputs: Vec<(String, Value)>,
}

impl Sources {
    pub fn new(recovery: &Recovery) -> laravel::Result<Self> {
        Ok(Self {
            recovery: serde_json::to_value(RecoveryInputs::from(recovery))?,
            outputs: Vec::new(),
        })
    }

    pub fn set_variables(&mut self, variables: Map<String, Value>) {
        self.recovery["variables"] = Value::Object(variables);
    }

    pub fn add(&mut self, step: &Step, outputs: Value) {
        self.outputs.retain(|(name, _)| *name != step.name);
        self.outputs.push((step.name.clone(), outputs));
    }

    pub fn bind(&self, step: &Step) -> laravel::Result<Value> {
        let schema = &step.agent.inputs;
        let mut inputs = Map::new();
        for (name, rules) in schema["properties"].as_object().into_iter().flatten() {
            let path = step.input_map.get(name).unwrap_or(name);
            if let Some(value) = self.find(path).or_else(|| rules.get("default")) {
                inputs.insert(name.clone(), value.clone());
            }
        }
        let inputs = Value::Object(inputs);
        jsonschema::validator_for(schema)?
            .validate(&inputs)
            .map_err(|error| {
                let place = error.instance_path();
                let step = &step.name;
                Error::msg(format!(
                    "The step `{step}` has wrong inputs{place}: {}",
                    error.masked()
                ))
            })?;
        Ok(inputs)
    }

    fn find(&self, path: &str) -> Option<&Value> {
        let Some((source, path)) = path.split_once('.') else {
            return self
                .recovery
                .get(path)
                .or_else(|| self.outputs.iter().rev().find_map(|(_, o)| o.get(path)));
        };
        if source == RECOVERY {
            return at_path(&self.recovery, path);
        }
        let (_, outputs) = self.outputs.iter().find(|(name, _)| name == source)?;
        at_path(outputs, path)
    }
}
