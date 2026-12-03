//! 파서 회귀 테스트: tests/fixtures/demo.json 은 합성 응답과 그 파싱 결과의 고정본이다.
//! 예전 TypeScript 파서가 만든 결과로, Rust 로 옮길 때 두 파서가 같은지 확인하는 데 썼다.
//! 파서를 일부러 바꿨으면 기댓값(expected)도 함께 고친다.
use lurkx::parse::{parse_conversation, parse_timeline};
use serde_json::{Value, json};

#[test]
fn parser_matches_snapshot() {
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
