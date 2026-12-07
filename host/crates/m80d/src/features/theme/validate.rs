//! Validation of a resolved theme (`docs/contracts/theme/README.md` "Validation"), reproducing the
//! reference `design/tools/m80design/validate.py` (`validate_findings`): the same checks in the
//! same order, the same keys and the same message text, so `fixtures/invalid_<case>.json`
//! `findings` come out exactly.
//!
//! Thresholds, the neutral hue's aliases and the other colour aliases come from the embedded
//! `design/tokens/core.json` (`validate`, `hue-neutral`, `aliases`), as for the reference. Where the
//! reference and the contract text differ, this follows the reference that generates the fixtures
//! (reported by the theme-host lane): a neutral-hue finding's `keys` are the tokens the aliases
//! name (`["text-2", "surface"]`; the message keeps the alias names), and `on-error` (= `bg`) on
//! `error` is checked as the last `on-contrast` finding.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use m80_ipc::api::theme::Problem;
use serde_json::Value;

use super::color::{self, Rgb};
use super::resolve::Resolved;
use super::source::{py_repr, token, HUES, TOKEN_COUNT};

/// `design/tokens/core.json`, embedded at build time.
const CORE_JSON: &str = include_str!("../../../../../../design/tokens/core.json");

const SURFACES: [&str; 4] = ["bg", "surface", "surface-2", "raise"];

/// A threshold and its text as the reference prints it (`%s` of the JSON number).
#[derive(Debug, Clone)]
struct Threshold {
    value: f64,
    shown: String,
}

#[derive(Debug, Clone)]
struct Rules {
    text: Threshold,
    muted: Threshold,
    hue: Threshold,
    on: Threshold,
    surface_step: Threshold,
    line_step: Threshold,
    /// Alias name → the colour token it names (`hue-neutral` → `text-2`, `on-error` → `bg`, ...).
    alias: BTreeMap<String, String>,
}

impl Rules {
    fn from_core(text: &str) -> Result<Rules, String> {
        let core: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let th = |k: &str| -> Result<Threshold, String> {
            let v = &core["validate"][k];
            let value = v.as_f64().ok_or_else(|| format!("validate.{k} is not a number"))?;
            Ok(Threshold {
                value,
                shown: py_repr(v),
            })
        };
        let mut alias = BTreeMap::new();
        for (part, name) in [
            ("base", "hue-neutral"),
            ("fill", "hue-neutral-fill"),
            ("edge", "hue-neutral-edge"),
            ("on", "hue-neutral-on"),
        ] {
            let target = core["hue-neutral"][part]
                .as_str()
                .ok_or_else(|| format!("hue-neutral.{part} is not a token name"))?;
            alias.insert(name.to_owned(), target.to_owned());
        }
        if let Some(m) = core["aliases"].as_object() {
            for (k, v) in m {
                let target = v.as_str().ok_or_else(|| format!("aliases.{k} is not a token name"))?;
                alias.insert(k.clone(), target.to_owned());
            }
        }
        if let Some((k, v)) = alias.iter().find(|(_, v)| token(v).is_none()) {
            return Err(format!("alias {k} names {v}, not a colour token"));
        }
        Ok(Rules {
            text: th("text")?,
            muted: th("muted")?,
            hue: th("hue")?,
            on: th("on")?,
            surface_step: th("surface-step")?,
            line_step: th("line-step")?,
            alias,
        })
    }

    /// The contract's values, used only if the embedded core.json were unusable (a build-time
    /// mistake the design-token suite and this module's tests catch).
    fn contract_defaults() -> Rules {
        let t = |value: f64, shown: &str| Threshold {
            value,
            shown: shown.to_owned(),
        };
        let alias = [
            ("hue-neutral", "text-2"),
            ("hue-neutral-fill", "raise"),
            ("hue-neutral-edge", "line"),
            ("hue-neutral-on", "bg"),
            ("on-error", "bg"),
        ]
        .into_iter()
        .map(|(a, b)| (a.to_owned(), b.to_owned()))
        .collect();
        Rules {
            text: t(7.0, "7.0"),
            muted: t(4.5, "4.5"),
            hue: t(3.0, "3.0"),
            on: t(4.5, "4.5"),
            surface_step: t(1.5, "1.5"),
            line_step: t(5.0, "5.0"),
            alias,
        }
    }
}

static RULES: LazyLock<Rules> = LazyLock::new(|| {
    Rules::from_core(CORE_JSON).unwrap_or_else(|e| {
        tracing::error!(error = %e, "embedded design/tokens/core.json: using the contract's thresholds");
        Rules::contract_defaults()
    })
});

struct Checker<'a> {
    rules: &'a Rules,
    c: [Rgb; TOKEN_COUNT],
    out: Vec<Problem>,
}

impl Checker<'_> {
    fn target<'k>(&'k self, k: &'k str) -> &'k str {
        self.rules.alias.get(k).map_or(k, String::as_str)
    }

    fn col(&self, k: &str) -> Rgb {
        token(k).map_or([0; 3], |i| self.c[i])
    }

    fn name(&self, k: &str) -> String {
        match self.rules.alias.get(k) {
            Some(t) => format!("{k} ({t})"),
            None => k.to_owned(),
        }
    }

    fn push(&mut self, rule: &str, a: &str, b: &str, what: String) {
        self.out.push(Problem {
            rule: rule.to_owned(),
            keys: vec![a.to_owned(), b.to_owned()],
            message: format!("{rule}: {what}"),
        });
    }

    fn ratio(&mut self, rule: &str, fg: &str, bg: &str, need: &Threshold) {
        let (tf, tb) = (self.target(fg).to_owned(), self.target(bg).to_owned());
        let r = color::contrast(self.col(&tf), self.col(&tb));
        if r < need.value {
            let what = format!(
                "{} on {} is {r:.2}:1, needs {}:1",
                self.name(fg),
                self.name(bg),
                need.shown
            );
            self.push(rule, &tf, &tb, what);
        }
    }

    fn step(&mut self, rule: &str, a: &str, b: &str, need: &Threshold) {
        let d = (color::lstar(self.col(a)) - color::lstar(self.col(b))).abs();
        if d < need.value {
            let what = format!("{a} and {b} differ by {d:.2} L*, need {}", need.shown);
            self.push(rule, a, b, what);
        }
    }
}

/// Every failed check, in the reference's order; empty = the theme is valid.
pub fn findings(r: &Resolved) -> Vec<Problem> {
    let rules = &*RULES;
    let mut k = Checker {
        rules,
        c: r.colors.map(color::snap),
        out: Vec::new(),
    };
    let hues: Vec<&str> = HUES.iter().copied().chain(["neutral"]).collect();
    for bg in SURFACES {
        k.ratio("text-contrast", "text", bg, &rules.text);
    }
    for bg in &SURFACES[..3] {
        k.ratio("muted-contrast", "muted", bg, &rules.muted);
    }
    for h in &hues {
        let base = format!("hue-{h}");
        k.ratio("hue-contrast", &base, "surface", &rules.hue);
        k.ratio("hue-contrast", &base, &format!("hue-{h}-fill"), &rules.hue);
    }
    k.ratio("on-contrast", "on-accent", "accent", &rules.on);
    for h in &hues {
        k.ratio("on-contrast", &format!("hue-{h}-on"), &format!("hue-{h}"), &rules.on);
    }
    if rules.alias.contains_key("on-error") {
        // content on a solid error block uses bg (core.json "aliases")
        k.ratio("on-contrast", "on-error", "error", &rules.on);
    }
    for (i, a) in SURFACES.iter().enumerate() {
        for b in &SURFACES[i + 1..] {
            if k.col(a) == k.col(b) {
                let what = format!(
                    "{a} and {b} are the same colour ({}) after snapping",
                    color::fmt(k.col(a))
                );
                k.push("distinct-surfaces", a, b, what);
            }
        }
    }
    for w in SURFACES.windows(2) {
        k.step("surface-step", w[0], w[1], &rules.surface_step);
    }
    k.step("line-step", "line", "surface", &rules.line_step);
    k.step("line-step", "line", "bg", &rules.line_step);
    k.out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_json_gives_the_contract_thresholds_and_aliases() {
        let r = Rules::from_core(CORE_JSON).unwrap();
        let d = Rules::contract_defaults();
        for (a, b) in [
            (&r.text, &d.text),
            (&r.muted, &d.muted),
            (&r.hue, &d.hue),
            (&r.on, &d.on),
            (&r.surface_step, &d.surface_step),
            (&r.line_step, &d.line_step),
        ] {
            assert_eq!((a.value, a.shown.as_str()), (b.value, b.shown.as_str()));
        }
        assert_eq!(r.alias, d.alias);
    }
}
