//! `m80ctl power get [--slot S] | set KEY=VALUE... [--scope S | --slot S] | override MODE
//! [--for DURATION] | history | refresh | watch` (`host/docs/ipc/power.md`).

use m80_ipc::api::power::{method, PowerGet, PowerHistory, Scope, SetPolicyResult};
use m80_ipc::api::Topic;
use serde_json::{json, Map, Value};

use super::{err, print_json, Ctx};

/// The `power` command.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// Display sleep: policy, state, overrides.
    Power {
        #[command(subcommand)]
        cmd: PowerCmd,
    },
}

/// `m80ctl power` subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum PowerCmd {
    /// Show the policy in effect, the display and user state, the override and the scope.
    Get {
        /// Show this slot's policy instead (global | this_computer); the scope does not change.
        #[arg(long)]
        slot: Option<String>,
    },
    /// Change policy keys (KEY=VALUE, e.g. dim_after_s=60 on_lock=dim brightness=55; brightness=null
    /// sets none); with --scope, make that scope active (no keys: just switch); with --slot, change
    /// that slot and leave the scope as it is.
    Set {
        /// KEY=VALUE pairs; values are JSON (numbers, true/false, null), else text.
        pairs: Vec<String>,
        /// global | this_computer.
        #[arg(long, conflicts_with = "slot")]
        scope: Option<String>,
        /// global | this_computer.
        #[arg(long)]
        slot: Option<String>,
    },
    /// awake [--for 1h] | sleep | none.
    Override {
        /// awake | sleep | none.
        mode: String,
        /// For how long (awake only): seconds, or with a unit: 90s, 15m, 2h.
        #[arg(long = "for", value_name = "DURATION")]
        for_s: Option<String>,
    },
    /// The device's last display transitions, newest first.
    History,
    /// Clear ghosting: one refresh pass on the keyboard (its display must be on).
    Refresh,
    /// Print `power` notifications until interrupted.
    Watch,
}

/// Parses `90`, `90s`, `15m`, `2h`.
fn duration_s(s: &str) -> Result<u64, String> {
    let s = s.trim();
    let (num, mul) = match s.chars().last() {
        Some('s') => (&s[..s.len() - 1], 1),
        Some('m') => (&s[..s.len() - 1], 60),
        Some('h') => (&s[..s.len() - 1], 3600),
        _ => (s, 1),
    };
    num.trim()
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(mul))
        .filter(|n| *n > 0)
        .ok_or_else(|| format!("bad duration {s:?} (e.g. 3600, 90s, 15m, 2h)"))
}

fn pairs_to_policy(pairs: &[String]) -> Result<Map<String, Value>, String> {
    let mut m = Map::new();
    for p in pairs {
        let (k, v) = p
            .split_once('=')
            .ok_or_else(|| format!("expected KEY=VALUE, got {p:?}"))?;
        let v: Value = serde_json::from_str(v).unwrap_or_else(|_| Value::String(v.into()));
        m.insert(k.trim().into(), v);
    }
    Ok(m)
}

fn print_get(g: &PowerGet) {
    let display = g.display.as_ref().map_or("— (no device)".to_string(), |d| {
        format!("{} ({}) since {}", d.state, d.why, d.since_ms)
    });
    println!("display   {display}");
    println!("user      {} (idle {} s)", g.user.state, g.user.idle_s);
    match &g.override_ {
        Some(o) => match o.until_ms {
            Some(t) => println!("override  {} until {t}", o.mode),
            None => println!("override  {}", o.mode),
        },
        None => println!("override  none"),
    }
    let name = |s: Scope| {
        serde_json::to_value(s)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_else(|| "?".into())
    };
    println!("scope     {}", name(g.scope));
    if let Some(slot) = g.slot.filter(|s| *s != g.scope) {
        println!("slot      {} (shown below)", name(slot));
    }
    print_policy(&serde_json::to_value(&g.policy).unwrap_or_default());
}

fn print_policy(p: &Value) {
    if let Some(m) = p.as_object() {
        for k in m80_proto_keys() {
            if let Some(v) = m.get(*k) {
                println!("  {k} = {v}");
            }
        }
    }
}

/// Policy keys in documentation order (the channel's; `brightness` last).
fn m80_proto_keys() -> &'static [&'static str] {
    &[
        "dim_after_s",
        "off_after_s",
        "dim_level",
        "on_lock",
        "wake_on_touch",
        "touch_awake_s",
        "always_on_clock",
        "pixel_shift",
        "static_limit_s",
        "brightness",
    ]
}

/// The params of `power.set_policy`.
fn set_params(
    pairs: &[String],
    scope: Option<String>,
    slot: Option<String>,
) -> Result<Value, String> {
    let mut params = json!({ "policy": pairs_to_policy(pairs)? });
    if let Some(s) = scope {
        params["scope"] = Value::String(s);
    }
    if let Some(s) = slot {
        params["slot"] = Value::String(s);
    }
    Ok(params)
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        let Cmd::Power { cmd } = self;
        let c = &ctx.client;
        match cmd {
            PowerCmd::Get { slot } => {
                let params = match slot {
                    Some(s) => json!({ "slot": s }),
                    None => json!({}),
                };
                let g: PowerGet = c.call(method::POWER_GET, &params).await.map_err(err)?;
                if ctx.json {
                    print_json(&g)
                } else {
                    print_get(&g)
                }
            }
            PowerCmd::Set { pairs, scope, slot } => {
                let params = set_params(&pairs, scope, slot)?;
                let r: SetPolicyResult = c
                    .call(method::POWER_SET_POLICY, &params)
                    .await
                    .map_err(|e| {
                        let key = match &e {
                            m80_ipc::ClientError::Rpc(o) if o.code == -32602 => o
                                .data
                                .as_ref()
                                .and_then(|d| d.get("key"))
                                .map(|k| format!("invalid value for {k}")),
                            _ => None,
                        };
                        key.unwrap_or_else(|| err(e))
                    })?;
                if ctx.json {
                    print_json(&r)
                } else {
                    print_policy(&serde_json::to_value(&r.policy).unwrap_or_default());
                }
            }
            PowerCmd::Override { mode, for_s } => {
                let mut params = json!({ "mode": mode });
                if let Some(d) = for_s {
                    params["for_s"] = json!(duration_s(&d)?);
                }
                let _: Value = c
                    .call(method::POWER_OVERRIDE, &params)
                    .await
                    .map_err(err)?;
                println!("ok");
            }
            PowerCmd::Refresh => {
                let _: Value = c
                    .call(method::POWER_REFRESH, &json!({}))
                    .await
                    .map_err(err)?;
                println!("ok");
            }
            PowerCmd::History => {
                let h: PowerHistory = c
                    .call(method::POWER_HISTORY, &json!({}))
                    .await
                    .map_err(err)?;
                if ctx.json {
                    print_json(&h)
                } else {
                    for e in h.events {
                        println!("{}  {:<7} {}", e.t_ms, e.state, e.why);
                    }
                }
            }
            PowerCmd::Watch => {
                let topic = Topic::named("power").ok_or("topic `power` is not registered")?;
                let mut notes = ctx
                    .client
                    .take_notifications()
                    .ok_or("notifications unavailable")?;
                ctx.client.subscribe(&[topic]).await.map_err(err)?;
                loop {
                    tokio::select! {
                        _ = tokio::signal::ctrl_c() => break,
                        n = notes.recv() => match n {
                            Some(n) if n.method == "power" => println!("{}", n.params),
                            Some(_) => {}
                            None => return Err("connection closed by m80d".into()),
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_and_pairs() {
        assert_eq!(duration_s("3600"), Ok(3600));
        assert_eq!(duration_s("90s"), Ok(90));
        assert_eq!(duration_s("15m"), Ok(900));
        assert_eq!(duration_s("2h"), Ok(7200));
        assert!(duration_s("0").is_err() && duration_s("x").is_err() && duration_s("").is_err());
        let m = pairs_to_policy(&["dim_after_s=60".into(), "on_lock=dim".into(), "pixel_shift=false".into()])
            .unwrap();
        assert_eq!(Value::Object(m), json!({"dim_after_s": 60, "on_lock": "dim", "pixel_shift": false}));
        assert!(pairs_to_policy(&["nope".into()]).is_err());
    }

    #[test]
    fn set_params_carry_brightness_scope_and_slot() {
        let p = set_params(&["brightness=55".into()], None, Some("global".into())).unwrap();
        assert_eq!(p, json!({"policy": {"brightness": 55}, "slot": "global"}));
        let p = set_params(&["brightness=null".into()], Some("this_computer".into()), None).unwrap();
        assert_eq!(p, json!({"policy": {"brightness": null}, "scope": "this_computer"}));
        assert_eq!(m80_proto_keys().last(), Some(&"brightness"));
    }

    #[test]
    fn scope_and_slot_together_are_refused_by_the_parser() {
        use clap::Parser;
        #[derive(Debug, clap::Parser)]
        struct Cli {
            #[command(subcommand)]
            cmd: PowerCmd,
        }
        assert!(Cli::try_parse_from(["x", "set", "--scope", "global", "--slot", "global"]).is_err());
        let c = Cli::try_parse_from(["x", "set", "dim_level=5", "--slot", "global"]).unwrap();
        assert!(matches!(c.cmd, PowerCmd::Set { slot: Some(_), scope: None, .. }));
        let c = Cli::try_parse_from(["x", "get", "--slot", "this_computer"]).unwrap();
        assert!(matches!(c.cmd, PowerCmd::Get { slot: Some(_) }));
        assert!(matches!(Cli::try_parse_from(["x", "refresh"]).unwrap().cmd, PowerCmd::Refresh));
    }
}
