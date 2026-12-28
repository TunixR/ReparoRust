use std::cmp::Ordering;

use serde::Deserialize;
use serde_json::Value;

use super::bindings::at_path;

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Condition {
    All {
        all: Vec<Condition>,
    },
    Any {
        any: Vec<Condition>,
    },
    Not {
        not: Box<Condition>,
    },
    Compare {
        field: String,
        op: Operator,
        #[serde(default)]
        value: Value,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Operator {
    Eq,
    Ne,
    In,
    NotIn,
    Lt,
    Le,
    Gt,
    Ge,
    IsNull,
    NotNull,
}

pub fn holds(condition: &Value, outputs: &Value) -> Result<bool, String> {
    Condition::deserialize(condition)
        .map_err(|_| "it isn't a condition".to_owned())?
        .holds(outputs)
}

impl Condition {
    fn holds(&self, outputs: &Value) -> Result<bool, String> {
        match self {
            Self::All { all } => every(all, outputs, true),
            Self::Any { any } => every(any, outputs, false).map(|none| !none),
            Self::Not { not } => not.holds(outputs).map(|held| !held),
            Self::Compare { field, op, value } => {
                let actual =
                    at_path(outputs, field).ok_or_else(|| format!("no output has `{field}`"))?;
                op.compare(actual, value).ok_or_else(|| {
                    format!("`{field}` can't be compared with the condition's value")
                })
            }
        }
    }
}

fn every(conditions: &[Condition], outputs: &Value, expected: bool) -> Result<bool, String> {
    for condition in conditions {
        if condition.holds(outputs)? != expected {
            return Ok(false);
        }
    }
    Ok(true)
}

impl Operator {
    fn compare(&self, actual: &Value, value: &Value) -> Option<bool> {
        match self {
            Self::Eq => Some(equal(actual, value)),
            Self::Ne => Some(!equal(actual, value)),
            Self::In => one_of(actual, value),
            Self::NotIn => one_of(actual, value).map(|found| !found),
            Self::Lt => order(actual, value).map(Ordering::is_lt),
            Self::Le => order(actual, value).map(Ordering::is_le),
            Self::Gt => order(actual, value).map(Ordering::is_gt),
            Self::Ge => order(actual, value).map(Ordering::is_ge),
            Self::IsNull => Some(actual.is_null()),
            Self::NotNull => Some(!actual.is_null()),
        }
    }
}

fn one_of(actual: &Value, values: &Value) -> Option<bool> {
    let values = values.as_array()?;
    Some(values.iter().any(|value| equal(actual, value)))
}

fn equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(_), Value::Number(_)) => order(left, right) == Some(Ordering::Equal),
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len() && left.iter().zip(right).all(|(l, r)| equal(l, r))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .all(|(name, l)| right.get(name).is_some_and(|r| equal(l, r)))
        }
        _ => left == right,
    }
}

fn order(left: &Value, right: &Value) -> Option<Ordering> {
    match (left, right) {
        (Value::String(left), Value::String(right)) => Some(left.cmp(right)),
        (Value::Number(l), Value::Number(r)) => match (l.as_i128(), r.as_i128()) {
            (Some(l), Some(r)) => Some(l.cmp(&r)),
            _ => l.as_f64()?.partial_cmp(&r.as_f64()?),
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::holds;

    fn outputs() -> Value {
        json!({
            "kind": "ui", "attempts": 2, "score": 2.0, "sure": true, "note": null,
            "tags": ["a", 1], "found": {"menu": {"items": 3}}
        })
    }

    fn compare(field: &str, op: &str, value: Value) -> Value {
        json!({"field": field, "op": op, "value": value})
    }

    #[test]
    fn a_condition_holds_or_not_on_the_outputs() {
        let yes = compare("sure", "eq", json!(true));
        let no = compare("sure", "eq", json!(false));
        let broken = compare("missing", "eq", json!(1));
        let cases = [
            (compare("kind", "eq", json!("ui")), true),
            (compare("kind", "eq", json!("network")), false),
            (compare("attempts", "eq", json!(2.0)), true),
            (compare("tags", "eq", json!(["a", 1.0])), true),
            (compare("tags", "eq", json!(["a"])), false),
            (
                compare("found", "eq", json!({"menu": {"items": 3.0}})),
                true,
            ),
            (compare("found", "eq", json!({"menu": {"items": 4}})), false),
            (compare("sure", "eq", json!(1)), false),
            (compare("kind", "ne", json!("network")), true),
            (compare("kind", "ne", json!("ui")), false),
            (compare("attempts", "in", json!([1, 2])), true),
            (compare("attempts", "in", json!([])), false),
            (compare("sure", "in", json!([1])), false),
            (compare("attempts", "not_in", json!([1, 3])), true),
            (compare("attempts", "not_in", json!([2])), false),
            (compare("attempts", "lt", json!(2.5)), true),
            (compare("attempts", "lt", json!(2)), false),
            (compare("attempts", "le", json!(2)), true),
            (compare("attempts", "le", json!(1)), false),
            (compare("score", "gt", json!(1)), true),
            (compare("score", "gt", json!(2)), false),
            (compare("kind", "gt", json!("network")), true),
            (compare("score", "ge", json!(2)), true),
            (compare("score", "ge", json!(3)), false),
            (json!({"field": "note", "op": "is_null"}), true),
            (json!({"field": "kind", "op": "is_null"}), false),
            (json!({"field": "kind", "op": "not_null"}), true),
            (json!({"field": "note", "op": "not_null"}), false),
            (json!({"field": "note", "op": "eq"}), true),
            (compare("found.menu.items", "eq", json!(3)), true),
            (json!({"all": [yes, yes]}), true),
            (json!({"all": [yes, no]}), false),
            (json!({"all": []}), true),
            (json!({"all": [no, broken]}), false),
            (json!({"any": [no, yes]}), true),
            (json!({"any": [no, no]}), false),
            (json!({"any": []}), false),
            (json!({"any": [yes, broken]}), true),
            (json!({"not": no}), true),
            (json!({"not": {"any": [no, yes]}}), false),
        ];
        for (condition, expected) in cases {
            assert_eq!(holds(&condition, &outputs()), Ok(expected), "{condition}");
        }
    }

    #[test]
    fn a_condition_that_makes_no_sense_on_the_outputs_is_an_error() {
        let broken = compare("missing", "eq", json!(1));
        let cases = [
            broken.clone(),
            json!({"field": "missing", "op": "is_null"}),
            json!({"field": "kind.name", "op": "not_null"}),
            json!({"not": broken}),
            json!({"any": [broken, compare("sure", "eq", json!(true))]}),
            compare("kind", "lt", json!(1)),
            compare("note", "ge", json!(1)),
            compare("kind", "in", json!("ui")),
            compare("kind", "like", json!("u%")),
            json!({"all": [], "op": "eq"}),
            json!({}),
        ];
        for condition in cases {
            assert!(holds(&condition, &outputs()).is_err(), "{condition}");
        }
    }
}
