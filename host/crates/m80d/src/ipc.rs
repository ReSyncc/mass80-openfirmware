//! JSON-RPC 2.0 server over the local socket / named pipe (see host/docs/IPC.md).
//!
//! * One JSON value per line in both directions.
//! * Requests on one connection are processed concurrently (a long `files.push` does not block a
//!   `status` call); responses may therefore arrive out of order — match them by `id`.
//! * Batches (JSON arrays) are processed sequentially and answered with one array.
//! * Notifications are delivered on topics the connection subscribed to; a client that does not
//!   read fast enough loses notifications (never responses).
//! * Methods other than `status`, `subscribe` and `unsubscribe`, and topics other than `link`, are
//!   served by the feature that declares them ([`crate::Feature`]); nothing here changes when a
//!   feature is added.

use std::collections::BTreeMap;

use m80_ipc::api::{self, method, notify, Topic};
use m80_ipc::local::{BoxStream, Listener};
use m80_ipc::rpc::{code, ErrorObject, Notification, Request, Response};
use m80_ipc::MAX_LINE;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::feature::{method_not_found, params, to_json};
use crate::service::ServiceHandle;

/// Queue depth per connection (lines).
const OUT_QUEUE: usize = 256;

/// Accepts connections until `shutdown` is cancelled.
pub async fn serve(mut listener: Listener, h: ServiceHandle, shutdown: CancellationToken) {
    tracing::info!(path = listener.path(), "IPC listening");
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => break,
            r = listener.accept() => match r {
                Ok(stream) => {
                    tokio::spawn(connection(stream, h.clone(), shutdown.clone()));
                }
                Err(e) => {
                    tracing::warn!(error = %e, "IPC accept failed");
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
            },
        }
    }
}

/// Executes one (non-subscription) method: `status` here, everything else by the feature that
/// declares it in [`Feature::methods`](crate::Feature::methods).
pub async fn dispatch(
    h: &ServiceHandle,
    method: &str,
    p: Option<Value>,
) -> Result<Value, ErrorObject> {
    if method == method::STATUS {
        return to_json(h.status());
    }
    match h.features().iter().find(|f| f.methods().contains(&method)) {
        Some(f) => f.call(h, method, p).await,
        None => Err(method_not_found(method)),
    }
}

struct Conn {
    h: ServiceHandle,
    out: mpsc::Sender<String>,
    topics: BTreeMap<Topic, JoinHandle<()>>,
}

impl Drop for Conn {
    fn drop(&mut self) {
        for (_, t) in std::mem::take(&mut self.topics) {
            t.abort();
        }
    }
}

fn line<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "null".into())
}

impl Conn {
    fn start_topic(&mut self, t: Topic) {
        if self.topics.contains_key(&t) {
            return;
        }
        let out = self.out.clone();
        let task = if t == Topic::Link {
            // The current status at once, then on every change of the link state or of the page the
            // device shows (`docs/contracts/gaps1/README.md` "Row 3"); a status equal to the last one
            // sent is not sent again.
            let h = self.h.clone();
            let mut rx = h.watch_link_status();
            Some(tokio::spawn(async move {
                let mut last: Option<api::LinkStatus> = None;
                loop {
                    rx.mark_seen();
                    let st = h.link_status();
                    if last.as_ref() != Some(&st) {
                        let n = Notification::new(notify::LINK_STATE, &st);
                        if let Err(mpsc::error::TrySendError::Closed(_)) = out.try_send(line(&n)) {
                            break;
                        }
                        last = Some(st);
                    }
                    if !rx.changed().await {
                        break;
                    }
                }
            }))
        } else {
            self.h
                .features()
                .iter()
                .find(|f| f.topics().contains(&t.as_str()))
                .and_then(|f| f.subscribe(&self.h, t.as_str(), out))
        };
        // A registered topic no running feature serves is accepted but stays silent.
        let task = task.unwrap_or_else(|| tokio::spawn(async {}));
        self.topics.insert(t, task);
    }

    fn topics_result(&self) -> Value {
        json!(api::TopicsResult {
            topics: self.topics.keys().cloned().collect()
        })
    }

    /// Handles subscribe/unsubscribe inline (they mutate connection state). Returns the response
    /// value and topics to start *after* the response is queued (so the subscribe reply precedes
    /// the first notification).
    fn subscription(
        &mut self,
        method: &str,
        p: Option<Value>,
    ) -> Result<(Value, Vec<Topic>), ErrorObject> {
        let a: api::TopicsParams = params(p)?;
        if method == method::SUBSCRIBE {
            let mut new: Vec<Topic> = a
                .topics
                .into_iter()
                .filter(|t| !self.topics.contains_key(t))
                .collect();
            new.sort();
            new.dedup();
            let mut all: Vec<Topic> = self
                .topics
                .keys()
                .cloned()
                .chain(new.iter().cloned())
                .collect();
            all.sort();
            Ok((json!(api::TopicsResult { topics: all }), new))
        } else {
            for t in a.topics {
                if let Some(task) = self.topics.remove(&t) {
                    task.abort();
                }
            }
            Ok((self.topics_result(), vec![]))
        }
    }

    /// Processes one request object; returns the response (None for notifications).
    async fn handle_inline(&mut self, v: Value) -> Option<Response> {
        let req: Request = match serde_json::from_value(v) {
            Ok(r) => r,
            Err(e) => {
                return Some(Response::err(
                    Value::Null,
                    ErrorObject::new(code::INVALID_REQUEST, e.to_string()),
                ))
            }
        };
        let result = if req.method == method::SUBSCRIBE || req.method == method::UNSUBSCRIBE {
            match self.subscription(&req.method, req.params) {
                Ok((v, start)) => {
                    for t in start {
                        self.start_topic(t);
                    }
                    Ok(v)
                }
                Err(e) => Err(e),
            }
        } else {
            dispatch(&self.h, &req.method, req.params).await
        };
        let id = req.id?;
        Some(match result {
            Ok(v) => Response::ok(id, v),
            Err(e) => Response::err(id, e),
        })
    }
}

async fn connection(stream: BoxStream, h: ServiceHandle, shutdown: CancellationToken) {
    let (rd, mut wr) = tokio::io::split(stream);
    let (out_tx, mut out_rx) = mpsc::channel::<String>(OUT_QUEUE);
    let writer = tokio::spawn(async move {
        while let Some(mut l) = out_rx.recv().await {
            l.push('\n');
            if wr.write_all(l.as_bytes()).await.is_err() {
                break;
            }
        }
    });
    let mut conn = Conn {
        h,
        out: out_tx.clone(),
        topics: BTreeMap::new(),
    };
    let mut reader = BufReader::new(rd);
    let mut buf = String::new();
    loop {
        buf.clear();
        let mut limited = (&mut reader).take(MAX_LINE as u64 + 1);
        let r = tokio::select! {
            _ = shutdown.cancelled() => break,
            r = limited.read_line(&mut buf) => r,
        };
        match r {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if buf.len() > MAX_LINE && !buf.ends_with('\n') {
            let e = Response::err(
                Value::Null,
                ErrorObject::new(code::INVALID_REQUEST, "line too long"),
            );
            let _ = out_tx.send(line(&e)).await;
            break;
        }
        let text = buf.trim();
        if text.is_empty() {
            continue;
        }
        let v: Value = match serde_json::from_str(text) {
            Ok(v) => v,
            Err(e) => {
                let r = Response::err(
                    Value::Null,
                    ErrorObject::new(code::PARSE_ERROR, e.to_string()),
                );
                let _ = out_tx.send(line(&r)).await;
                continue;
            }
        };
        match v {
            Value::Array(items) => {
                if items.is_empty() {
                    let r = Response::err(
                        Value::Null,
                        ErrorObject::new(code::INVALID_REQUEST, "empty batch"),
                    );
                    let _ = out_tx.send(line(&r)).await;
                    continue;
                }
                let mut rsps = Vec::new();
                for item in items {
                    if let Some(r) = conn.handle_inline(item).await {
                        rsps.push(r);
                    }
                }
                if !rsps.is_empty() {
                    let _ = out_tx.send(line(&rsps)).await;
                }
            }
            Value::Object(ref o)
                if o.get("method")
                    .and_then(Value::as_str)
                    .is_some_and(|m| m == method::SUBSCRIBE || m == method::UNSUBSCRIBE) =>
            {
                // Subscription changes are applied in order, inline. The response is queued
                // before the new topics start, so it precedes their first notification.
                let req: Result<Request, _> = serde_json::from_value(v.clone());
                match req {
                    Ok(req) => {
                        let res = conn.subscription(&req.method, req.params);
                        let (rsp, start) = match res {
                            Ok((val, start)) => (req.id.map(|id| Response::ok(id, val)), start),
                            Err(e) => (req.id.map(|id| Response::err(id, e)), vec![]),
                        };
                        if let Some(r) = rsp {
                            let _ = out_tx.send(line(&r)).await;
                        }
                        for t in start {
                            conn.start_topic(t);
                        }
                    }
                    Err(e) => {
                        let r = Response::err(
                            Value::Null,
                            ErrorObject::new(code::INVALID_REQUEST, e.to_string()),
                        );
                        let _ = out_tx.send(line(&r)).await;
                    }
                }
            }
            other => {
                let h = conn.h.clone();
                let out = out_tx.clone();
                tokio::spawn(async move {
                    let req: Request = match serde_json::from_value(other) {
                        Ok(r) => r,
                        Err(e) => {
                            let r = Response::err(
                                Value::Null,
                                ErrorObject::new(code::INVALID_REQUEST, e.to_string()),
                            );
                            let _ = out.send(line(&r)).await;
                            return;
                        }
                    };
                    let result = dispatch(&h, &req.method, req.params).await;
                    if let Some(id) = req.id {
                        let r = match result {
                            Ok(v) => Response::ok(id, v),
                            Err(e) => Response::err(id, e),
                        };
                        let _ = out.send(line(&r)).await;
                    }
                });
            }
        }
    }
    drop(conn);
    drop(out_tx);
    let _ = writer.await;
}
