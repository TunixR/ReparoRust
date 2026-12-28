use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Map, Value};

use super::payload::{ErroredAct, UiLogEntry};
use crate::models::Recovery;

#[derive(Serialize, JsonSchema)]
pub struct RecoveryInputs {
    process_name: String,
    platform: String,
    os: String,
    variables: Map<String, Value>,
    ui_log: Vec<UiLogEntry>,
    errored_act: ErroredAct,
    model: String,
}

impl From<&Recovery> for RecoveryInputs {
    fn from(recovery: &Recovery) -> Self {
        Self {
            process_name: recovery.process_name.clone(),
            platform: recovery.platform.clone(),
            os: recovery.os.clone(),
            variables: recovery.variables.0.clone(),
            ui_log: recovery.ui_log.0.clone(),
            errored_act: ErroredAct {
                case_id: recovery.errored_case_id.clone(),
                activity_id: recovery.errored_activity_id.clone(),
                activity_name: recovery.errored_activity_name.clone(),
                event_id: recovery.errored_event_id.clone(),
                event_name: recovery.errored_event_name.clone(),
                task_id: recovery.errored_task_id.clone(),
                action_type: recovery.errored_action_type.clone(),
                application: recovery.errored_application.clone(),
                input: recovery.errored_input.clone(),
                error_code: recovery.errored_error_code.clone(),
                error_description: recovery.errored_error_description.clone(),
            },
            model: recovery.process_model.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use schemars::generate::SchemaSettings;
    use serde_json::{Map, Value, json};

    use super::RecoveryInputs;

    #[test]
    fn the_schema_describes_the_inputs_an_agent_gets() {
        let event = json!({
            "case_id": "17", "activity_id": null, "activity_name": null, "event_id": "e-1",
            "event_name": null, "action_type": "click", "application": null, "input": null
        });
        let with = |own: Value| {
            let mut whole = event.clone();
            whole
                .as_object_mut()
                .unwrap()
                .extend(own.as_object().unwrap().clone());
            whole
        };
        let logged = with(json!({
            "ui_element_target": "#open", "ui_group": null, "previous_state": null,
            "timestamp": "2026-12-23T09:15:00+00:00", "current_state": "invoice open"
        }));
        let errored = with(json!({"error_code": "GONE", "error_description": "No #pay"}));
        let inputs = serde_json::to_value(RecoveryInputs {
            process_name: "Pay supplier invoices".into(),
            platform: "Playwright".into(),
            os: "Linux".into(),
            variables: Map::from_iter([("invoice".to_owned(), json!("INV-7"))]),
            ui_log: vec![serde_json::from_value(logged).unwrap()],
            errored_act: serde_json::from_value(errored).unwrap(),
            model: "<definitions/>".into(),
        })
        .unwrap();

        let schema = SchemaSettings::default()
            .for_serialize()
            .into_generator()
            .into_root_schema_for::<RecoveryInputs>();

        let validator = jsonschema::validator_for(schema.as_value()).unwrap();
        assert!(validator.is_valid(&inputs), "{inputs}");
        let mut described: Vec<_> = schema.as_value()["properties"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        let mut expected = [
            "process_name",
            "platform",
            "os",
            "variables",
            "ui_log",
            "errored_act",
            "model",
        ];
        expected.sort_unstable();
        described.sort_unstable();
        assert_eq!(described, expected);
    }
}
