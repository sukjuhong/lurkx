//! TS 버전 파서와 같은 결과인지: tests/fixtures/demo.json (gen-fixtures.ts 로 만든 데모 응답 + TS 결과)
use lurkx::parse::{parse_conversation, parse_timeline};
use serde_json::{Value, json};

#[test]
fn same_as_typescript_parser() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("fixtures/demo.json")).unwrap();
    assert!(!cases.is_empty());
    for case in &cases {
        let body = &case["body"];
        let actual = match case["focal"].as_str() {
            Some(focal) => {
                let c = parse_conversation(body, focal);
                json!({ "focal": c.focal, "parents": c.parents, "replies": c.replies })
            }
            None => json!(parse_timeline(body)),
        };
        assert_eq!(actual, case["expected"], "{}", case["name"]);
    }
}
