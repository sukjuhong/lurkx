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

/// 데모 데이터: 난수를 쓰는 순서까지 TS 버전과 같아서, 같은 시드면 같은 응답이 나온다
#[test]
fn demo_data_same_as_typescript() {
    use lurkx::demo::{DemoData, detail_body, home_body, profile_body};
    const NOW: i64 = 1_795_780_800_000; // gen-fixtures.ts 의 NOW
    let cases: Vec<Value> = serde_json::from_str(include_str!("fixtures/demo.json")).unwrap();
    let mut expected = cases.iter().map(|c| (&c["name"], &c["body"]));
    let mut check = |body: Value| {
        let (name, want) = expected.next().expect("case");
        assert!(&body == want, "{name}");
    };
    for seed in [1, 2, 3] {
        let mut data = DemoData::new(seed, || NOW);
        let mut last = Value::Null;
        for _ in 0..2 {
            last = home_body(data.page("for-you", 20, None));
            check(last.clone());
        }
        let tweets = parse_timeline(&last);
        for t in &tweets[..3] {
            check(detail_body(data.conversation(&t.id)));
        }
        let author = data.user(&tweets[0].author.screen_name);
        check(profile_body(data.page("profile", 10, author)));
    }
}
