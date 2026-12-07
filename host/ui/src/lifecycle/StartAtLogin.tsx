import { useId, useState } from "react";
import { useLifecycleActions } from "./actions";
import { useLifecycle } from "./LifecycleProvider";
import styles from "./Lifecycle.module.css";
import { LinkButton, Mono, Note, Switch } from "./Parts";
import { S } from "./strings";
import type { LoginItem } from "./types";

type Actions = ReturnType<typeof useLifecycleActions>;

/** The login item is on in the app's sense: it will start a service at the next login. */
const isOn = (l: LoginItem) => l.enabled && l.health !== "off" && l.health !== "blocked" && l.health !== "unsupported" && l.health !== "unknown";

/**
 * The Start at login line that closes the body in `stopped`, `failed_to_start`, `crashed` and `wrong_version`
 * (states.md): the state in words, then a link. `unsupported`, `unknown` and an unread login item: no line.
 */
export function LoginLine({ actions }: { actions: Actions }) {
  const { loginItem, lifecycle } = useLifecycle();
  if (!loginItem) return null;
  const h = loginItem.health;
  if (h === "unsupported" || h === "unknown") return null;
  if (h === "blocked") {
    return <p className={styles.loginLine}>{lifecycle?.app.platform === "windows" ? S.loginBlockedWindows : S.loginBlocked}</p>;
  }
  const on = isOn(loginItem);
  return (
    <p className={styles.loginLine}>
      {on ? S.loginOn : S.loginOff}{" "}
      <LinkButton small disabled={actions.busy !== null} onClick={() => void actions.setLoginItem(!on)}>
        {on ? S.turnOff : S.turnOn}
      </LinkButton>
    </p>
  );
}

/**
 * The Start at login row of the Service panel (README "Start at login row"): the switch, its caption on Device (the
 * compact row on Overview has none) and the note under it by `health`.
 */
export function LoginRow({ variant, actions, canRestart }: { variant: "overview" | "device"; actions: Actions; canRestart: boolean }) {
  const { loginItem, lifecycle } = useLifecycle();
  const noteId = useId();
  // The knob shows the requested state at once and moves back when the change is refused (switch.md).
  const [want, setWant] = useState<boolean | null>(null);
  const compact = variant === "overview";
  const l = loginItem;
  const h = l?.health ?? "unknown";
  const disabled = h === "unsupported" || h === "unknown";
  const why = h === "unsupported" ? S.notAvailableSystem : h === "unknown" ? S.notAvailableMissing : null;
  const caption = why ?? S.startAtLoginCaption;
  const hasNote = h === "other_program" || h === "missing_program" || h === "blocked";
  const windows = lifecycle?.app.platform === "windows";
  const checked = want ?? (l ? l.enabled && !disabled : false);
  const useCopy = (
    <LinkButton small disabled={actions.busy !== null} onClick={() => void actions.useThisCopy(canRestart)}>
      {S.useThisCopy}
    </LinkButton>
  );
  return (
    <>
      <label className={`${styles.row} ${compact ? styles.compact : ""} ${disabled ? styles.off : ""}`}>
        <span className={styles.rowLabel}>
          <b>{S.startAtLogin}</b>
          {compact ? null : <small>{caption}</small>}
        </span>
        <Switch
          checked={checked}
          disabled={!l || actions.busy !== null}
          reason={why ?? undefined}
          tip={l?.path ?? undefined}
          label={S.startAtLogin}
          describedBy={hasNote ? noteId : undefined}
          onChange={(on) => {
            setWant(on);
            void actions.setLoginItem(on).finally(() => setWant(null));
          }}
        />
      </label>
      <div id={noteId}>
        {h === "other_program" && l ? (
          <Note end={undefined}>
            {S.startsOther} <Mono>{l.program ?? ""}</Mono>
            {S.startsOtherRest} {useCopy}
          </Note>
        ) : null}
        {h === "missing_program" ? (
          <Note warn>
            {S.startsMissing} {useCopy}
          </Note>
        ) : null}
        {h === "blocked" ? <Note warn>{windows ? S.blockedWindows : S.blockedMac}</Note> : null}
      </div>
    </>
  );
}
