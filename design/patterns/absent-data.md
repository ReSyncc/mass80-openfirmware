# Absent data

Data goes missing often: a sensor does not exist, the link drops, a program stops. Every screen must look
complete and honest in each case. This pattern gives the rules. State definitions are in
`foundations/states.md`.

## Rules

1. **Never leave a blank hole.** Keep the label and the layout. Replace only the value.
2. **Absent is a long dash glyph (U+2014)** in the value's own token, set in `color.muted`, shown as soon as the
   computer reports the value does not exist. The unit is hidden, the bar shows only its track, and the note at
   the right says "NOT AVAILABLE".
3. **Stale after 3 s.** A value with no update for 3 s keeps its last value in `color.muted`, the bar keeps its
   lit count in `color.muted`, and the note becomes a `color.warn` dot with "NO DATA <n> S". Never show stale data
   in normal colours.
4. **Link lost after 15 s.** After 15 s with no update at all the link counts as lost and every screen moves to
   its no-computer state.
5. **Never show zero for unknown.** 0 % means measured as zero.
6. **No computer is a state, not an error.** The keyboard stays usable: Home shows the clock, Settings works,
   pages whose content comes from the computer show the empty state. Quick Actions is the exception when it has this
   computer's layout: the grid stays and its buttons turn Unavailable.
7. **Say a reason only where it helps**, in the note at the right of the label row (`type.mono-s`,
   `color.muted`), or in the empty state's hint line.
8. **Do not animate the change.** Values switch instantly; the screen repaints only changed boxes.
9. **Recovery is automatic.** When data returns, the screen returns to live with no tap.

## Cases

| Case | Shown |
|---|---|
| Stat missing (no GPU) | Row stays. Label "GPU ACTIVE", value "—" in `type.num-l`, empty bar, note "NOT AVAILABLE" |
| Part of a note missing | The missing part is "—": "TEMP —" |
| Network value stale | Last values and arrows in `color.muted`, `color.warn` dot and "NO DATA 12 S" in the note |
| Stats strip value stale or absent | Value in `color.muted` (or `image.muted`), or "—"; no note (no room). Network is not offered in a strip |
| Lost link (15 s) | Chip: `color.off` dot, "NO COMPUTER" in `color.muted`. Home: clock, no image, no widgets. Stats, plugin pages, and Quick Actions with no layout: empty state "No computer connected" with a hint. Quick Actions with this computer's layout: the grid stays, push and toggle buttons Unavailable, a tap says "<Label> needs the computer", folders and Back work. Settings works |
| Quick Action with no reply | No acknowledgement 5 s after the press: the failed flash and "<Label> failed: no reply" |
| Computer attached, no Quick Actions | Empty state "No Quick Actions yet" / "ADD BUTTONS IN THE APP" (not an error) |
| Stat a computer cannot measure (`cpu_temp`, `gpu_mem`, `gpu_temp` without the sensor or GPU) | Absent: the card stays where the computer placed it, "—", empty bar, "NOT AVAILABLE" |
| Service not running (desktop) | Every page body is the service body of its state (starting, stopped, did not start, quit unexpectedly, not responding, restarting, cannot be used): a glyph tile, a title that names the state, the reason in one sentence, and the buttons that state allows, such as "Start the service" or "Try again". The sidebar stays: keyboard card "Unknown", the service row with the state's words. States, strings and layout: `screens/desktop/states.md` |
| Service not running (keyboard view) | Same as lost link |
| No keyboard (desktop) | Overview's body is the no-keyboard empty state: "No keyboard found", "The MASS80 service is running but cannot see the keyboard. Check these, in order:", three numbered steps, secondary button "Check USB ports", and the status line "Looking for the keyboard on USB · next try in 4 s (attempt 3)". Other pages keep what works without the keyboard and say so in the panel that needs it. The sidebar card reads "Not connected" |
| Keyboard in safe mode (desktop) | The app cannot restart the keyboard: in safe mode the normal link is down. Device shows the safe-mode banner, "The keyboard is in safe mode", a reason sentence and the two ways out as steps done **on the keyboard**: "Start normally" (tap Start normally on the keyboard screen) and "Write other firmware" (tap Flash mode on the keyboard, then use a flashing tool). The Restart panel's controls are disabled and its head says "Not available in safe mode". Other pages show their no-keyboard forms; the sidebar card reads "Safe mode" with a `color.warn` dot (`components/desktop/banner.md`) |
| Stat stale or absent (desktop) | Same rules as the keyboard: stale after 3 s (last value in `color.muted`, `color.warn` dot, "NO DATA <n> S"), absent at once ("—", "NOT AVAILABLE"); a value the device did not report on Overview or Device reads "—" in `color.muted` with the tooltip "The keyboard did not report this." |
| Safe mode reason unknown (desktop) | The banner shows the reason when the service provides one, and the generic sentence "It started with only the basics." otherwise. The service does not report the reason yet, nor reliably that the keyboard is in safe mode (its USB port looks the same in flash mode), so the banner appears only once safe mode is reported. A reported M-Panel cause is stated plainly ("The keyboard reported that its M-Panel was removed when it started."); no text tells the user to remove or attach the M-Panel or presents that as a way into safe mode |
| No artwork | A normal form, not an error (media in a browser never provides cover art): the full widget with the placeholder tile (music-note glyph) in place of the cover; Home keeps its wallpaper, or `color.bg` if there is none (see `home-widgets.md`) |
| Transport only | Placeholder tile, at most the playing app's name, transport controls; no progress row; widget 188 high |
| Media absent | The widget never appears. No placeholder, no empty frame; Home is the idle lock screen |
| No wallpaper, no computer | Home uses `color.bg` with theme tokens; the clock stays |
| Sound, no computer | No sound entry point on Home (`home-none` is that look); an open sound panel closes and no level bar shows |
| Sound feature off for this computer, or no sound state from it | No entry point and no level bar; Home is complete without them |
| Output with no volume control | Panel: "THIS OUTPUT HAS NO VOLUME CONTROL" in muted in place of the slider, value "—"; the mute button stays while the computer says mute works, else it is disabled. Level bar: only for mute changes, empty track, "—" or "MUTED" |
| Sound change refused, or not confirmed within 1 s | The control returns to the computer's last state and the failed toast names it: "<Label> failed: <reason>" with the label "Volume", "Mute", "Unmute", "Mic mute" or "Mic unmute" ("Volume failed: no reply" after 1 s) |
| No microphone on the computer | Panel row "No microphone" / "NOT FOUND", no button; no microphone glyph on the entry point |
| Time unknown (not set since the keyboard was last unplugged) | Home and the ambient clock show "--:--"; Home's large layout shows "TIME NOT SET" in place of the date; Settings, Keyboard shows "—" and "NOT SET" |
| Syncing | Chip "SYNCING <NAME>"; on Home with no widget, a `color.accent` bar under it; touch keeps working |
| No SD card | About, Storage reads "NO CARD" |

## Examples

Stats, GPU absent, network stale (`glyph` style):

```
GPU ACTIVE                          NOT AVAILABLE     (type.mono-s, color.muted)
—                                                     (type.num-l, color.muted)
[track only]                                          (color.track)

NETWORK                          * NO DATA 12 S       (dot in color.warn)
↑ 1.0 KB/s     ↓ 1.0 MB/s                             (values and arrows in color.muted)
```

Toast on a failed Quick Action: "Mute failed: no reply".

## Do and don't

* Do keep the label so the user knows what is missing.
* Do use the same dash glyph everywhere.
* Don't hide a row because its data is absent; layout must not jump.
* Don't show an error colour for a normal absence. `color.error` is for failure only.
* Don't show a spinner on the keyboard. Use a progress bar or nothing.

## Open points

* Detecting safe mode on the desktop, and its reason, needs a contract (see the case above).
