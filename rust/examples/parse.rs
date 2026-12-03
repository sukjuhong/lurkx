//! 응답 JSON(stdin) → 파싱한 트윗 JSON(stdout). TS 버전과 결과를 비교할 때 쓴다.
//!   cargo run -q --example parse < body.json
//!   cargo run -q --example parse -- --focal <id> < detail.json
use std::io::Read;

use lurkx::parse::{parse_conversation, parse_timeline};
use serde_json::{Value, json};

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("stdin");
    let body: Value = serde_json::from_str(&input).expect("JSON");
    let args: Vec<String> = std::env::args().collect();
    let out = match args.iter().position(|a| a == "--focal").and_then(|i| args.get(i + 1)) {
        Some(focal) => {
            let c = parse_conversation(&body, focal);
            json!({ "focal": c.focal, "parents": c.parents, "replies": c.replies })
        }
        None => json!(parse_timeline(&body)),
    };
    println!("{}", serde_json::to_string_pretty(&out).expect("serialize"));
}
