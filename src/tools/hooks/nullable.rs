use serde_json::{Map, Value};

const CHOICES: [&str; 4] = ["type", "enum", "anyOf", "oneOf"];

pub fn is_nullable(rules: &Value) -> bool {
    let mut choices = CHOICES
        .iter()
        .filter_map(|choice| Some((*choice, rules.get(choice)?)))
        .peekable();
    choices.peek().is_some() && choices.all(|(choice, options)| allows_null(choice, options))
}

pub fn without_null(rules: &mut Value) {
    let Some(rules) = rules.as_object_mut() else {
        return;
    };
    for choice in CHOICES {
        let Some(Value::Array(options)) = rules.get_mut(choice) else {
            continue;
        };
        options.retain(|option| !is_null(choice, option));
        if options.len() == 1 && choice != "enum" {
            let only = options.remove(0);
            put_in_place(rules, choice, only);
        }
    }
}

fn allows_null(choice: &str, options: &Value) -> bool {
    let options = options.as_array().map(Vec::as_slice).unwrap_or_default();
    options.len() > 1 && options.iter().any(|option| is_null(choice, option))
}

fn is_null(choice: &str, option: &Value) -> bool {
    match choice {
        "enum" => option.is_null(),
        "type" => option == "null",
        _ => option["type"] == "null",
    }
}

fn put_in_place(rules: &mut Map<String, Value>, choice: &str, only: Value) {
    rules.remove(choice);
    match only {
        Value::Object(only) => {
            for (name, rule) in only {
                rules.entry(name).or_insert(rule);
            }
        }
        name => {
            rules.insert(choice.to_owned(), name);
        }
    }
}
