//! @name@: the m80d feature against m80-sim (scaffolded; extend with the contract's acceptance tests).

mod common;

use serde_json::json;

#[tokio::test]
async fn @name@_get_answers() {
    let t = common::start(|_| {}, |_| {});
    t.linked(1).await;
    let v = m80d::ipc::dispatch(&t.h, "@name@.get", None).await.unwrap();
    assert_eq!(v, json!({}));
    t.shutdown().await;
}
