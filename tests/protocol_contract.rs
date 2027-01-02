use saccade_browser::{ApproxTokenCounter, BudgetOptions, Observation, TokenCounter, budget, diff};

const OBSERVATION: &str = include_str!("../examples/observation.json");
const BEFORE: &str = include_str!("../examples/observation-before.json");
const AFTER: &str = include_str!("../examples/observation-after.json");

fn parse(source: &str) -> Observation {
    let observation: Observation = serde_json::from_str(source).expect("valid observation JSON");
    observation.validate().expect("valid observation");
    observation
}

#[test]
fn example_budget_is_explicit_and_resumable() {
    let observation = parse(OBSERVATION);
    let counter = ApproxTokenCounter::default();
    let options = BudgetOptions::new(60).with_goal("checkout");
    let first = budget(&observation, &options, &counter).expect("budget succeeds");

    assert!(!first.complete);
    assert!(first.budget.estimated_tokens <= 60);
    assert_eq!(first.budget.estimated_tokens, counter.count(&first.content));
    assert!(first.content.contains("hidden by the token budget"));
    assert!(first.next_cursor.is_some());

    let second = budget(
        &observation,
        &BudgetOptions::new(10_000)
            .with_goal("checkout")
            .with_cursor(first.next_cursor.unwrap()),
        &counter,
    )
    .expect("continuation succeeds");

    assert!(second.complete);
    assert_eq!(
        first.stats.nodes_included + second.stats.nodes_included,
        observation.nodes.len()
    );
}

#[test]
fn budget_serializes_complete_envelope() {
    let observation = parse(OBSERVATION);
    let result = budget(
        &observation,
        &BudgetOptions::new(120),
        &ApproxTokenCounter::default(),
    )
    .expect("budget succeeds");
    let value = serde_json::to_value(&result).expect("serializes");

    assert_eq!(value["protocol"], "0.2");
    assert_eq!(value["document"], "d1");
    assert_eq!(value["complete"], false);
    assert!(value.get("next_cursor").is_some());
    assert_eq!(value["budget"]["max_tokens"], 120);
}

#[test]
fn json_delta_never_contains_a_sensitive_value() {
    let page = |value: &str| {
        parse(&format!(
            r#"{{"document":"d1","nodes":[{{"id":"e1","role":"textbox","name":"Password",
            "value":"{value}","interactive":true,"sensitive":true}}]}}"#
        ))
    };
    let delta = diff(&page("old-secret"), &page("new-secret")).expect("diff succeeds");
    let json = serde_json::to_string(&delta).expect("serializes");

    assert_eq!(
        delta.changed.len(),
        1,
        "the change itself is still reported"
    );
    assert!(!json.contains("old-secret"));
    assert!(!json.contains("new-secret"));
}

#[test]
fn example_delta_reports_changes() {
    let before = parse(BEFORE);
    let after = parse(AFTER);
    let delta = diff(&before, &after).expect("diff succeeds");

    assert!(!delta.is_empty());
    assert_eq!(delta.added.len(), 1);
    assert_eq!(delta.changed.len(), 1);
    assert_eq!(delta.removed.len(), 2);
    assert!(delta.render_text().contains('+'));
    assert!(delta.render_text().contains('~'));
    assert!(delta.render_text().contains('-'));
}
