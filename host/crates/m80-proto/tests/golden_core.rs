//! Channel-independent rules: typed messages against `docs/protocol/vectors/core.json`.

mod common;

use m80_proto::msg::{ErrPayload, ErrorCode, Message};

#[test]
fn typed_messages_match_golden_bytes() {
    common::check_typed(
        "core",
        |name| match name {
            "err_unknown_channel" => {
                Some(ErrPayload::new(ErrorCode::UnknownMethod, "unknown channel").encode())
            }
            _ => None,
        },
        |name, p| match name {
            "err_unknown_channel" => Some(ErrPayload::decode(p).unwrap().encode()),
            _ => None,
        },
    );
}

#[test]
fn unknown_channel_error_decodes() {
    let all = common::channel("core");
    let v = all
        .iter()
        .find(|v| v.name == "err_unknown_channel")
        .unwrap();
    let e = ErrPayload::decode(&v.payload).unwrap();
    assert_eq!(
        (e.code, e.msg.as_str()),
        (ErrorCode::UnknownMethod, "unknown channel")
    );
}
