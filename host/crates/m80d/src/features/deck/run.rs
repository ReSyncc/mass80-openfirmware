//! Presses and runs (contract README "Running a press", "Toggles and live state", "Action types";
//! ipc.md "deck.test").
//!
//! Only a button id comes from the keyboard. What runs is looked up in the **current stored
//! configuration**, so nothing received from the keyboard, a plugin or the network chooses what
//! runs. A run event is refused, with no run, in the contract's order: not a button of the
//! configuration, a folder (ignored), no action, imported, the computer locked (sampled now), a run
//! of this button not ended, the type not available. Every other run event runs once: after 2 s an
//! ACK `running`, at the end first the STATE_SET it caused (a toggle flip), then the final ACK, then
//! the log entry and the `result` notification. The service never stops a run it started.

use std::sync::Arc;
use std::time::Duration;

use m80_ipc::api::deck::{Action, ButtonCfg, DeckNote, InputNote, LogEntry, TestResult};
use m80_ipc::rpc::ErrorObject;
use m80_proto::chan::deck::{self as chan, Ack, Input, InputEvent};
use m80_proto::msg::Message;
use serde_json::Value;

use super::actions::{InputEv, RunCtx, RunOutcome, RunSource, StateSource};
use super::core::{find, lock, now_ms, Core, Early};
use super::exec::{CommandSpec, Executor, MediaKey, ProcessEnd};
use super::reasons::{refusal, Failure};
use super::validate::{self, Ctx, Mode};
use crate::feature::BoxFuture;
use crate::service::ServiceHandle;

/// A run still going this long after its run event is acknowledged `running`.
pub const RUNNING_ACK_AFTER: Duration = Duration::from_secs(2);
/// `deck.test` answers after at most this long.
pub const TEST_WAIT: Duration = Duration::from_secs(10);
/// Presses remembered per session (for `up` after `long`).
const PRESSES_KEPT: usize = 64;

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RunEnd {
    pub result: Result<(), Failure>,
    /// A command's output (its last 4096 bytes).
    pub output: Vec<u8>,
}

impl RunEnd {
    fn ok() -> RunEnd {
        RunEnd {
            result: Ok(()),
            output: Vec::new(),
        }
    }

    fn fail(f: Failure) -> RunEnd {
        RunEnd {
            result: Err(f),
            output: Vec::new(),
        }
    }
}

/// A `multi` step as an action (`params` absent or null: `{}`, as `deck.set` validated it).
fn step_action(v: &Value) -> Option<Action> {
    let kind = v.get("type")?.as_str()?.to_owned();
    let params = match v.get("params") {
        None | Some(Value::Null) => Value::Object(Default::default()),
        Some(p) => p.clone(),
    };
    Some(Action { kind, params })
}

/// A run task's end; a task that panicked is a failed run.
fn ended(r: Result<RunEnd, tokio::task::JoinError>) -> RunEnd {
    r.unwrap_or_else(|e| RunEnd::fail(Failure::plugin(format!("the action stopped: {e}"))))
}

fn source_name(s: RunSource) -> &'static str {
    match s {
        RunSource::Press => "press",
        RunSource::Long => "long",
        RunSource::Test => "test",
    }
}

fn input_ev(e: InputEvent) -> InputEv {
    match e {
        InputEvent::Down => InputEv::Down,
        InputEvent::Up => InputEv::Up,
        InputEvent::Long => InputEv::Long,
        InputEvent::Cancel => InputEv::Cancel,
    }
}

/// The command a `command` action starts: the program and exactly its arguments (validated by
/// `deck.set`; never a command line).
pub(crate) fn command_spec(params: &Value) -> CommandSpec {
    let s = |v: &Value| v.as_str().map(str::to_owned);
    let mut spec = CommandSpec {
        program: params["program"].as_str().unwrap_or_default().into(),
        args: params["args"]
            .as_array()
            .map(|a| a.iter().filter_map(s).collect())
            .unwrap_or_default(),
        cwd: params["cwd"].as_str().map(Into::into),
        env: params["env"]
            .as_object()
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| s(v).map(|v| (k.clone(), v)))
                    .collect()
            })
            .unwrap_or_default(),
    };
    spec.env.sort();
    spec
}

/// One of the executor's key or open operations, on a blocking thread.
async fn blocking(
    ex: Arc<dyn Executor>,
    f: impl FnOnce(&dyn Executor) -> Result<(), super::exec::ExecError> + Send + 'static,
) -> RunEnd {
    match tokio::task::spawn_blocking(move || f(&*ex)).await {
        Ok(Ok(())) => RunEnd::ok(),
        Ok(Err(e)) => RunEnd::fail(Failure::ours(e.0)),
        Err(e) => RunEnd::fail(Failure::ours(format!("the action stopped: {e}"))),
    }
}

impl Core {
    /// True when the action's type (and every step's) can run now.
    pub(crate) fn available(&self, a: &Action) -> bool {
        match a.kind.as_str() {
            "multi" => a.params["steps"]
                .as_array()
                .is_some_and(|steps| {
                    steps.iter().all(|s| {
                        step_action(s).is_some_and(|s| s.kind != "multi" && self.available(&s))
                    })
                }),
            k if validate::BUILTIN_TYPES.contains(&k) => true,
            k => self.actions.get(k).is_some(),
        }
    }

    /// Runs `action` once (no refusal check here).
    pub(crate) fn execute(self: &Arc<Self>, action: Action, ctx: RunCtx) -> BoxFuture<'static, RunEnd> {
        let core = self.clone();
        Box::pin(async move {
            let p = &action.params;
            match action.kind.as_str() {
                "command" => match core.executor.command(command_spec(p)).await {
                    Ok(f) => RunEnd {
                        result: match f.end {
                            ProcessEnd::Exited(0) => Ok(()),
                            ProcessEnd::Exited(n) => Err(Failure::exit_code(n)),
                            ProcessEnd::Signalled(s) => Err(Failure::signal(s)),
                        },
                        output: f.output,
                    },
                    Err(e) => RunEnd::fail(Failure::ours(e.0)),
                },
                "open" => {
                    let target = p["target"].as_str().unwrap_or_default().to_owned();
                    blocking(core.executor.clone(), move |ex| ex.open(&target)).await
                }
                "hotkey" => {
                    let keys: Vec<String> = p["keys"]
                        .as_array()
                        .map(|a| a.iter().filter_map(|k| k.as_str().map(str::to_owned)).collect())
                        .unwrap_or_default();
                    blocking(core.executor.clone(), move |ex| ex.hotkey(&keys)).await
                }
                "media" => match p["key"].as_str().and_then(MediaKey::parse) {
                    Some(k) => blocking(core.executor.clone(), move |ex| ex.media(k)).await,
                    None => RunEnd::fail(Failure::ours(super::exec::NOT_SUPPORTED)),
                },
                "text" => {
                    let text = p["text"].as_str().unwrap_or_default().to_owned();
                    blocking(core.executor.clone(), move |ex| ex.type_text(&text)).await
                }
                "page" => core.page_action(p["page"].as_str().unwrap_or_default()),
                "multi" => {
                    let delay = Duration::from_millis(p["delay_ms"].as_u64().unwrap_or(0));
                    let steps: Vec<Action> = p["steps"]
                        .as_array()
                        .map(|a| {
                            a.iter().filter_map(step_action).collect()
                        })
                        .unwrap_or_default();
                    let mut output = Vec::new();
                    for (k, step) in steps.into_iter().enumerate() {
                        if k > 0 && !delay.is_zero() {
                            tokio::time::sleep(delay).await;
                        }
                        let end = core.execute(step, ctx.clone()).await;
                        output.extend_from_slice(&end.output);
                        let keep = output.len().saturating_sub(super::exec::OUTPUT_MAX);
                        output.drain(..keep);
                        if let Err(f) = end.result {
                            return RunEnd {
                                result: Err(Failure::step(k + 1, f)),
                                output,
                            };
                        }
                    }
                    RunEnd {
                        result: Ok(()),
                        output,
                    }
                }
                kind => {
                    let (Some(t), Some(h)) = (core.actions.get(kind), core.h.get().cloned()) else {
                        return RunEnd::fail(Failure::ours(refusal::NOT_AVAILABLE));
                    };
                    let params = action.params.clone();
                    match t.run(&h, ctx, &params).await {
                        RunOutcome::Ok => RunEnd::ok(),
                        RunOutcome::Failed(d) => RunEnd::fail(Failure::plugin(d)),
                    }
                }
            }
        })
    }

    /// Runs `action` in a task of its own, so that a plugin type that panics ends its run (failed)
    /// instead of leaving the button running for ever.
    fn spawn_run(self: &Arc<Self>, action: Action, ctx: RunCtx) -> tokio::task::JoinHandle<RunEnd> {
        tokio::spawn(self.execute(action, ctx))
    }

    /// The `page` action: PAGE to the keyboard of this session, if it can take it.
    fn page_action(&self, page: &str) -> RunEnd {
        match self.active_gen() {
            Some(gen) => {
                let p = chan::Page { page: page.into() };
                self.send(gen, chan::method::PAGE, p.encode());
                RunEnd::ok()
            }
            None => RunEnd::fail(Failure::ours("no keyboard")),
        }
    }

    fn ack(&self, gen: u64, button: &str, press: u64, ok: bool, reason: Option<String>, running: bool) {
        let a = Ack {
            button: button.into(),
            press,
            ok,
            reason,
            running: running.then_some(true),
        };
        self.send(gen, chan::method::ACK, a.encode());
    }

    // ---- INPUT ------------------------------------------------------------------------------

    /// An INPUT EVT of the session `gen` (controller task: must not block). None: the link showed no
    /// session yet; such an INPUT is applied by its session's `on_linked` if it followed an ACTIVE
    /// ([`super::core::Early`]).
    pub(crate) fn on_input(self: &Arc<Self>, h: &ServiceHandle, gen: Option<u64>, i: Input) {
        if !i.valid() {
            tracing::debug!(?i, "deck: INPUT with a bad id dropped");
            return;
        }
        let Some(gen) = self.current_or_keep(gen, Early::Input(i.clone())) else {
            return;
        };
        let (button, run) = {
            let mut st = lock(&self.st);
            let s = &mut st.session;
            if !(s.linked && s.active && s.gen == gen) {
                tracing::info!(button = %i.button, ev = i.ev.as_str(), "deck: INPUT before this session's ACTIVE named this computer; ignored");
                return;
            }
            let pos = s.presses.iter().position(|(p, _, _)| *p == i.press);
            let run = match i.ev {
                InputEvent::Down => {
                    if pos.is_none() {
                        s.presses.push_back((i.press, i.button.clone(), false));
                    }
                    None
                }
                InputEvent::Long => {
                    match pos {
                        Some(p) => s.presses[p].2 = true,
                        None => s.presses.push_back((i.press, i.button.clone(), true)),
                    }
                    Some(RunSource::Long)
                }
                InputEvent::Up => {
                    let had_long = pos.is_some_and(|p| s.presses[p].2);
                    if let Some(p) = pos {
                        s.presses.remove(p);
                    }
                    (!had_long).then_some(RunSource::Press)
                }
                InputEvent::Cancel => {
                    if let Some(p) = pos {
                        s.presses.remove(p);
                    }
                    None
                }
            };
            // forget the oldest presses first, those without `long` before any with it (an `up`
            // after a forgotten `long` would run the button a second time)
            while s.presses.len() > PRESSES_KEPT {
                let at = s.presses.iter().position(|p| !p.2).unwrap_or(0);
                s.presses.remove(at);
            }
            (find(&st.cfg.pages, &i.button).map(|(_, b)| b.clone()), run)
        };
        self.notify(DeckNote::Input(InputNote {
            page: i.page.clone(),
            button: i.button.clone(),
            ev: i.ev.as_str().into(),
            press: i.press,
        }));
        // a plugin type sees every INPUT of its buttons, before the run its run event starts; not
        // of a button that is not tested here (imported), nor while the computer is locked, so a
        // type acting on `down` cannot get around those two refusals
        if let Some((b, t)) = button.as_ref().and_then(|b| {
            let t = self.actions.get(&b.action.as_ref()?.kind)?;
            Some((b, t))
        }) {
            if !b.imported && !self.executor.session_locked() {
                t.on_input(h, &i.button, input_ev(i.ev));
            }
        }
        if let Some(source) = run {
            self.run_event(gen, i.press, &i.button, &i.page, source);
        }
    }

    fn refuse(&self, gen: u64, press: u64, entry: LogEntry) {
        let f = Failure::ours(entry.detail.clone());
        let button = entry.button.clone().unwrap_or_default();
        self.ack(gen, &button, press, false, f.ack_reason(), false);
        self.log(entry);
    }

    /// A run event: refused in the contract's order, or run.
    fn run_event(self: &Arc<Self>, gen: u64, press: u64, id: &str, page: &str, source: RunSource) {
        let refused = |b: Option<&ButtonCfg>, page: &str, detail: &str| LogEntry {
            t_ms: now_ms(),
            button: Some(id.to_owned()),
            label: b.map(|b| b.label.clone()).unwrap_or_default(),
            page: Some(page.to_owned()),
            action: b.and_then(|b| b.action.clone()),
            source: source_name(source).into(),
            ok: false,
            result: "refused".into(),
            detail: detail.into(),
            ms: None,
        };
        let (b, bpage) = {
            let st = lock(&self.st);
            match find(&st.cfg.pages, id) {
                Some((p, b)) => (b.clone(), p.id.clone()),
                None => {
                    drop(st);
                    return self.refuse(gen, press, refused(None, page, refusal::NOT_CONFIGURED));
                }
            }
        };
        if b.kind == "folder" {
            tracing::debug!(button = id, "deck: a run event of a folder is ignored");
            return;
        }
        let Some(action) = b.action.clone() else {
            return self.refuse(gen, press, refused(Some(&b), &bpage, refusal::NO_ACTION));
        };
        if b.imported {
            return self.refuse(gen, press, refused(Some(&b), &bpage, refusal::NOT_TESTED));
        }
        if self.executor.session_locked() {
            return self.refuse(gen, press, refused(Some(&b), &bpage, refusal::LOCKED));
        }
        let busy = !lock(&self.st).running.insert(id.to_owned());
        if busy {
            return self.refuse(gen, press, refused(Some(&b), &bpage, refusal::STILL_RUNNING));
        }
        if !self.available(&action) {
            lock(&self.st).running.remove(id);
            return self.refuse(gen, press, refused(Some(&b), &bpage, refusal::NOT_AVAILABLE));
        }
        let core = self.clone();
        tokio::spawn(async move {
            let t_ms = now_ms();
            let t0 = tokio::time::Instant::now();
            let ctx = RunCtx {
                button: Some(b.id.clone()),
                source,
            };
            let mut run = core.spawn_run(action.clone(), ctx);
            let end = tokio::select! {
                e = &mut run => ended(e),
                _ = tokio::time::sleep(RUNNING_ACK_AFTER) => {
                    core.ack(gen, &b.id, press, true, None, true);
                    ended(run.await)
                }
            };
            let ms = t0.elapsed().as_millis() as u64;
            core.finish(Some((gen, press)), Some(&b), Some(bpage), action, source, t_ms, ms, &end);
        });
    }

    /// The end of a run: the toggle flip (STATE_SET), the final ACK (presses), the log entry and the
    /// `result` notification. Returns the entry.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn finish(
        &self,
        ack: Option<(u64, u64)>,
        b: Option<&ButtonCfg>,
        page: Option<String>,
        action: Action,
        source: RunSource,
        t_ms: u64,
        ms: u64,
        end: &RunEnd,
    ) -> LogEntry {
        if let Some(b) = b {
            if end.result.is_ok() && self.state_source(&action.kind) == StateSource::Press {
                self.flip_if_toggle(&b.id);
            }
            lock(&self.st).running.remove(&b.id);
        }
        if let (Some((gen, press)), Some(b)) = (ack, b) {
            let reason = end.result.as_ref().err().and_then(Failure::ack_reason);
            self.ack(gen, &b.id, press, end.result.is_ok(), reason, false);
        }
        let entry = LogEntry {
            t_ms,
            button: b.map(|b| b.id.clone()),
            label: b.map(|b| b.label.clone()).unwrap_or_default(),
            page,
            action: Some(action),
            source: source_name(source).into(),
            ok: end.result.is_ok(),
            result: if end.result.is_ok() { "ok" } else { "failed" }.into(),
            detail: end
                .result
                .as_ref()
                .err()
                .map(Failure::log_detail)
                .unwrap_or_default(),
            ms: Some(ms),
        };
        self.log(entry.clone());
        entry
    }

    fn flip_if_toggle(&self, id: &str) {
        let is_toggle = find(&lock(&self.st).cfg.pages, id).is_some_and(|(_, b)| b.kind == "toggle");
        if is_toggle {
            self.flip(id);
        }
    }

    // ---- deck.test --------------------------------------------------------------------------

    /// `deck.test`: runs `action` now, as a press would, except that it is never refused because the
    /// computer is locked and sends no ACK; answers after the run ends, at most 10 s.
    pub(crate) async fn test(self: &Arc<Self>, params: Option<Value>) -> Result<TestResult, ErrorObject> {
        let m = match params {
            Some(Value::Object(m)) => m,
            _ => {
                return Err(validate::Invalid {
                    key: "action".into(),
                    reason: None,
                    message: "the action is required".into(),
                }
                .rpc())
            }
        };
        let action_v = m.get("action").cloned().unwrap_or(Value::Null);
        let button_id = match m.get("button") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => return Err(invalid("button", "button must be a button id")),
        };
        let (pages, page_ids) = {
            let st = lock(&self.st);
            let ids: Vec<String> = st.cfg.pages.iter().map(|p| p.id.clone()).collect();
            (st.cfg.pages.clone(), ids)
        };
        let action = {
            let store = &self.store;
            let has_image = |hex: &str| store.has_image(hex);
            let ctx = Ctx {
                mode: Mode::Set,
                old: &[],
                library: &self.library,
                actions: &self.actions,
                has_image: &has_image,
                renderer: &*self.renderer,
            };
            validate::action(&ctx, &action_v, "action", &page_ids, true).map_err(|e| e.rpc())?
        };
        let button = match &button_id {
            None => None,
            Some(id) => match find(&pages, id) {
                Some((p, b)) if b.action.as_ref() == Some(&action) => Some((b.clone(), p.id.clone())),
                _ => {
                    return Err(invalid(
                        "button",
                        "button must be a stored button with this action",
                    ))
                }
            },
        };
        let refused = |detail: &str| {
            let e = LogEntry {
                t_ms: now_ms(),
                button: button.as_ref().map(|(b, _)| b.id.clone()),
                label: button.as_ref().map(|(b, _)| b.label.clone()).unwrap_or_default(),
                page: None,
                action: Some(action.clone()),
                source: "test".into(),
                ok: false,
                result: "refused".into(),
                detail: detail.into(),
                ms: None,
            };
            self.log(e);
            TestResult {
                ok: false,
                result: "refused".into(),
                detail: detail.into(),
                ms: None,
                log: String::new(),
            }
        };
        if let Some((b, _)) = &button {
            // the person tested it here: confirmed, whatever the outcome
            self.clear_imported(&b.id, &action);
        }
        if !self.available(&action) {
            return Ok(refused(refusal::NOT_AVAILABLE));
        }
        if let Some((b, _)) = &button {
            // one run per button at a time (a plugin type is never run twice at once for a button)
            if !lock(&self.st).running.insert(b.id.clone()) {
                return Ok(refused(refusal::STILL_RUNNING));
            }
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        let core = self.clone();
        let b = button.map(|(b, _)| b);
        tokio::spawn(async move {
            let t_ms = now_ms();
            let t0 = tokio::time::Instant::now();
            let ctx = RunCtx {
                button: b.as_ref().map(|b| b.id.clone()),
                source: RunSource::Test,
            };
            let end = ended(core.spawn_run(action.clone(), ctx).await);
            let ms = t0.elapsed().as_millis() as u64;
            let entry = core.finish(None, b.as_ref(), None, action, RunSource::Test, t_ms, ms, &end);
            let _ = tx.send((entry, end.output));
        });
        Ok(match tokio::time::timeout(TEST_WAIT, rx).await {
            Ok(Ok((entry, output))) => TestResult {
                ok: entry.ok,
                result: entry.result,
                detail: entry.detail,
                ms: entry.ms,
                log: String::from_utf8_lossy(&output).into_owned(),
            },
            _ => TestResult {
                ok: true,
                result: "ok".into(),
                detail: refusal::STILL_RUNNING.into(),
                ms: None,
                log: String::new(),
            },
        })
    }
}

fn invalid(key: &str, message: &str) -> ErrorObject {
    validate::Invalid {
        key: key.into(),
        reason: None,
        message: message.into(),
    }
    .rpc()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_command_is_its_program_and_arguments_exactly() {
        let s = command_spec(&json!({"program": "/usr/bin/open", "args": ["-a", "Terminal"]}));
        assert_eq!(s.program, std::path::PathBuf::from("/usr/bin/open"));
        assert_eq!(s.args, ["-a", "Terminal"]);
        assert_eq!((s.cwd, s.env.len()), (None, 0));
        let s = command_spec(&json!({"program": "/x", "cwd": "/w", "env": {"B": "2", "A": "1"}}));
        assert_eq!(s.cwd, Some("/w".into()));
        assert_eq!(s.env, [("A".to_string(), "1".to_string()), ("B".into(), "2".into())]);
    }
}
