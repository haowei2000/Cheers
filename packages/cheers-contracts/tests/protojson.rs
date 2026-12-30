use cheers_contracts::{chat::v1::SendMessageRequest, testing::v1::JsonCompatibilitySample};
use prost::{Message, Name};
use serde_json::Value;

fn check<T: Message + Default + Name>(case: &Value) {
    let decoded = cheers_contracts::protojson::from_value::<T>(case["input"].clone());
    if case["reject"].as_bool() == Some(true) {
        assert!(decoded.is_err(), "{} accepted invalid input", case["id"]);
    } else {
        let actual =
            cheers_contracts::protojson::to_value(&decoded.expect("valid fixture")).unwrap();
        assert_eq!(actual, case["expected"], "{}", case["id"]);
    }
}

#[test]
fn shared_protojson_fixtures() {
    let fixtures: Vec<Value> =
        serde_json::from_str(include_str!("../fixtures/protojson.json")).unwrap();
    for case in fixtures {
        match case["type"].as_str().unwrap() {
            "send" => check::<SendMessageRequest>(&case),
            "send_v2" => check::<cheers_contracts::chat::v2::SendMessageRequest>(&case),
            "receipt" => check::<cheers_contracts::chat::v2::SubmissionReceipt>(&case),
            "error" => check::<cheers_contracts::chat::v2::ErrorEnvelope>(&case),
            "sample" => check::<JsonCompatibilitySample>(&case),
            other => panic!("unknown fixture type {other}"),
        }
    }
}
