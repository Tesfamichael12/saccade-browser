//! The published schemas must describe what the program really reads and writes.

use saccade_browser::config::{Limits, Settings};
use saccade_browser::net::{DataMode, Download, NetworkTotals};
use saccade_browser::receipt::{Receipt, TokenCosts};
use saccade_browser::trace::{Entry, Manifest};
use saccade_browser::workflow::parse_steps;
use serde_json::{Value, json};

fn read(path: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Check the parts of JSON Schema that our schemas use, except patterns.
fn fits(value: &Value, schema: &Value, root: &Value) -> Result<(), String> {
    let wrong = |what: &str| Err(format!("{what}: {value}"));
    if let Some(path) = schema["$ref"].as_str() {
        return fits(value, root.pointer(&path[1..]).unwrap(), root);
    }
    if schema["const"] != Value::Null && schema["const"] != *value {
        return wrong("not the constant");
    }
    if let Some(all) = schema["enum"].as_array()
        && !all.contains(value)
    {
        return wrong("not in the list");
    }
    for (word, exact) in [("anyOf", false), ("oneOf", true)] {
        if let Some(all) = schema[word].as_array() {
            let good = all.iter().filter(|one| fits(value, one, root).is_ok());
            let good = good.count();
            if good == 0 || exact && good > 1 {
                return wrong(word);
            }
        }
    }
    let kind = match schema["type"].as_str() {
        Some("object") => value.is_object(),
        Some("array") => value.is_array(),
        Some("string") => value.is_string(),
        Some("boolean") => value.is_boolean(),
        Some("integer") => value.is_i64() || value.is_u64(),
        Some("number") => value.is_number(),
        Some(other) => panic!("the test does not know {other}"),
        None => true,
    };
    if !kind {
        return wrong("wrong type");
    }
    for name in schema["required"].as_array().into_iter().flatten() {
        if value.get(name.as_str().unwrap()).is_none() {
            return wrong(&format!("{name} is missing"));
        }
    }
    for (name, part) in value.as_object().into_iter().flatten() {
        match schema["properties"].get(name) {
            Some(known) => fits(part, known, root)?,
            None if schema["additionalProperties"] == false => {
                return wrong(&format!("unknown {name}"));
            }
            None => {}
        }
    }
    if let (Some(all), Some(items)) = (value.as_array(), schema.get("items")) {
        for one in all {
            fits(one, items, root)?;
        }
    }
    Ok(())
}

fn receipt() -> Receipt {
    Receipt {
        protocol: "0.2".to_owned(),
        task: Some("shop".to_owned()),
        success: false,
        steps: 2,
        steps_passed: 1,
        stopped_by: Some("unexpected_result".to_owned()),
        tokens: TokenCosts {
            output_estimated: 10,
            tool_descriptions_estimated: Some(5),
            counter: "o200k_base".to_owned(),
        },
        network: NetworkTotals::default(),
        duration_ms: 3,
        data_mode: DataMode::Lite,
        estimated_price: Some(0.1),
        largest: vec![Download {
            site: "example.com".to_owned(),
            kind: "script".to_owned(),
            bytes: 7,
        }],
    }
}

#[test]
fn receipts_fit_their_schema() {
    let schema = read("schemas/receipt.schema.json");
    let full = serde_json::to_value(receipt()).unwrap();
    assert_eq!(fits(&full, &schema, &schema), Ok(()));
    // Everything in the schema exists.
    for name in schema["properties"].as_object().unwrap().keys() {
        assert!(full.get(name).is_some(), "{name}");
    }
    let small = Receipt {
        task: None,
        stopped_by: None,
        estimated_price: None,
        largest: Vec::new(),
        ..receipt()
    };
    let small = serde_json::to_value(small).unwrap();
    assert_eq!(fits(&small, &schema, &schema), Ok(()));
}

#[test]
fn manifests_fit_their_schema() {
    let schema = read("schemas/trace-manifest.schema.json");
    let manifest = Manifest {
        format: 1,
        saccade: "0.1.0".to_owned(),
        browser: "Chrome".to_owned(),
        url: "https://example.com/".to_owned(),
        settings: Settings {
            limits: Limits::default(),
            ..Settings::default()
        },
        started_ms: 1,
        seed: 2,
        timezone: Some("Africa/Addis_Ababa".to_owned()),
        seen: vec!["time".to_owned()],
        removed: [("cookies".to_owned(), 1)].into(),
        left_out: vec!["x".to_owned()],
        files: vec![Entry {
            name: "receipt.json".to_owned(),
            size: 1,
            sha256: "0".repeat(64),
        }],
    };
    let full = serde_json::to_value(manifest).unwrap();
    assert_eq!(fits(&full, &schema, &schema), Ok(()));
    for name in schema["properties"].as_object().unwrap().keys() {
        assert!(full.get(name).is_some(), "{name}");
    }
}

#[test]
fn the_steps_schema_and_the_program_agree() {
    let schema = read("schemas/steps.schema.json");
    let mut lists = vec![read("examples/shop.json")];
    for group in ["failures", "correct"] {
        let cases = read("bench/steps.json");
        for case in cases[group].as_array().unwrap() {
            lists.push(case["steps"].clone());
        }
    }
    lists.push(json!([
        {"select": "e2", "option": "Hawassa", "expect": [{"url": "/done"}, {"role": "dialog", "gone": true}]},
        {"scroll": "down"}, {"scroll": "e5"}, {"press": "Enter", "on": "textbox:Search"},
        {"open": "example.com", "accept_dialog": true, "on_fail": [{"click": "button:Close"}]},
        {"fill": {"role": "textbox", "name": "PIN", "in": "Card"}, "value_env": "PIN",
         "expect": {"contains": "ok", "states": ["disabled"], "value": "1"}, "timeout_ms": 5},
    ]));
    assert!(lists.len() > 30);
    for list in &lists {
        assert!(parse_steps(list).is_ok(), "{list}");
        assert_eq!(fits(list, &schema, &schema), Ok(()));
    }
    for wrong in [
        json!({"click": "e1"}),
        json!([{}]),
        json!([{"clik": "e1"}]),
        json!([{"click": "e1", "press": "Enter"}]),
        json!([{"click": "e1", "expect": {"text": "x"}}]),
        json!([{"click": {"role": "button"}}]),
    ] {
        assert!(parse_steps(&wrong).is_err(), "{wrong}");
        assert!(fits(&wrong, &schema, &schema).is_err(), "{wrong}");
    }
}
