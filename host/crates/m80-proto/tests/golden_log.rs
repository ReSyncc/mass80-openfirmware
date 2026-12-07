//! Channel 255 (log): typed messages against `docs/protocol/vectors/log.json`.

mod common;

use m80_proto::chan::log::LogLine;
use m80_proto::msg::Message;

#[test]
fn typed_messages_match_golden_bytes() {
    common::check_typed(
        "log",
        |name| match name {
            "log_evt" => Some(
                LogLine {
                    lvl: 3,
                    tag: "main".into(),
                    msg: "hello".into(),
                }
                .encode(),
            ),
            _ => None,
        },
        |name, p| match name {
            "log_evt" => Some(LogLine::decode(p).unwrap().encode()),
            _ => None,
        },
    );
}
