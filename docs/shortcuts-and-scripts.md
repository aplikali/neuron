# Shortcuts and scripts

Status: implemented, except where marked "not yet": `neuron.layer.toggle`, the HUD position setting and the
approval of scripts that come from someone else.

Layers say what each device input does. Shortcuts add actions on key combinations, wherever the keys come
from. Two new actions, `text` and `script`, cover what a fixed list of actions cannot: typing characters the
keyboard layout lacks, picking among several of them, running a command. Neuron ships no feature for one
particular need, such as an accent picker or bracket keys: those are short scripts written by users, like the
[example](#example-an-accent-picker) at the end of this page.

## Shortcuts

A shortcut is a key, with or without modifiers, the moment it fires, and the action it triggers. All shortcuts form
one list, and each one says where it applies: in which profiles, for which devices. A game profile is simply left
out of the shortcuts that would get in its way.

- **Key.** A position (HID usage), like every key in Neuron. The desktop editor shows US QWERTY labels.
  Capturing A on an AZERTY keyboard shows Q and matches the physical key you pressed.
- **Modifiers.** `ctrl`, `alt`, `shift` and `gui` (⌘ on macOS, the Windows key on Windows). They are a set of
  their own, not key names: left and right are not told apart. A shortcut can have no modifier (F17 alone).
  Caps Lock is not a modifier: ⌥A matches whether it is on or not, and a script can read it (`event.capsLock`).
- **Profiles and devices.** `profiles` and `devices` restrict a shortcut. Left out, a shortcut applies to all of
  them, including profiles created and devices connected later; a list applies to those only. Profiles are named
  by their id, the name of their file (see [layers.md](layers.md#profile-format)), while the app shows their
  names. Devices are named by the `DeviceId` the I/O layer gives them, and a press whose device cannot be told
  only matches shortcuts without `devices`.
- **Trigger.** A shortcut fires when its key is pressed, with `"on": "release"` when it is released, or with
  `"on": "double"` when it is tapped twice, as ⇧⇧ or ⌘⌘ in some apps. Nothing about releases is built into
  actions: typing a choice when ⌥ is let go, for instance, is a release shortcut on ⌥ that calls a script.

### Matching

- **Once per press, after layers.** Each press is matched when it arrives, against the key it resolves to: the
  key of a press the layers pass through, or the last key of a `keys` action. If a layer turns a mouse button
  into F17, the F17 shortcut fires, and `devices` is checked against the mouse. This happens before outputs shared
  by several presses are merged, so two buttons mapped to F17 both trigger it. The decision is remembered: the
  press's repeats and its release follow it, as for layers. Shortcuts also see keyboards Neuron has no model
  for, such as a laptop's built-in keyboard.
- **Modifiers in effect.** The modifiers the focused app would see at that moment, from any device and on either
  side: those passed through, those held by layer outputs, and those of the `keys` action itself.
- **Exact match.** A shortcut matches when exactly its modifiers are in effect, so ⌥E and ⌥⇧E are two
  shortcuts.
- **Precedence.** A shortcut limited to some profiles wins over one for all profiles, then one limited to some
  devices wins over one for all devices. Two shortcuts that can match the same press and are limited in the same
  way are a mistake reported by `Shortcuts::problems`; the first one in the list wins.
- **Consumed.** A press that matches a shortcut produces no layer output, and neither its repeats nor its release
  reach the focused app. Modifiers already held stay as they are.
- **Releases.** A release shortcut has no modifiers: it fires on every release of its key, whatever else is
  held, and its key can be a modifier, on either side. It consumes nothing: the release reaches the app if the
  press did, so no key is left stuck. Its action is pressed and released at once. Release shortcuts on the same
  key follow the same precedence.
- **Double taps.** Two taps of the key alone, on one device, the second pressed less than 400 ms after the first,
  as for a double click, and released less than 400 ms after its press. Anything else breaks it: a key pressed
  with either tap or between them (⌥ followed by ⌥E is no double tap), a modifier in effect, a key held long
  enough to repeat, a click, Caps Lock, or a change of the shortcut list. Like a release shortcut, it has no
  modifiers, takes either side of a modifier, consumes nothing (both taps reach the app: Neuron cannot know at
  the first one that a second will follow), and fires on the second release, pressed and released at once,
  after the key's release shortcut if it has one. A third tap starts over. The engine learns the time of each
  event from the platform layer.
- **Neuron's own events are never matched.** Layer outputs, typed text, `neuron.press` and replayed input are
  marked as Neuron's, so a script that presses F17 does not trigger the F17 shortcut again.
- **One-shot layers.** The action that counts is the one finally chosen: a press whose shortcut has a `layer`
  action keeps a one-shot layer engaged, as a layer action on an input does.

`neuron-core` does the matching, as part of the layer engine: it stays free of I/O and returns the action to
carry out, `text` and `script` included, for the app to run.

## Actions

Shortcuts take the actions of layers (`keys`, `media`, `button`, `scroll`, `layer`, `profile`, `device`,
`disabled`) and two new ones, which inputs on layers can use too:

- `text`: types a string, accented characters and emoji included, whatever the keyboard layout.
- `script`: runs JavaScript, see [Scripts](#scripts).

A `layer` action on a shortcut engages the layer of that id in the profile in use; a profile without one does
nothing with it. A shortcut for every profile thus engages "hypershift" in each profile that has a layer of
that id.

On a shortcut, a `keys` action sends exactly its keys: the events it posts leave the shortcut's modifiers out of
their flags, so ⌥E set to F1 sends F1. An app that follows modifier keys on its own rather than through the flags
of each event still sees ⌥ held. Text is posted without modifiers, so a held ⌥ does not alter it.

**Repeats** follow [layers.md](layers.md#runtime-rules): `keys` repeats its last key and `media` its media key;
`button`, `layer` and `disabled` ignore repeats; `text` types again; `script` runs again with `event.repeat`
set. Mouse buttons do not auto-repeat, so text on a mouse button is typed once per press.

### Typing characters

`text` and `neuron.type` send characters, not keys, and reaching the app is best effort:

- **macOS:** a key event carrying a Unicode string (`CGEventKeyboardSetUnicodeString`). Apps built on the
  standard text system accept it; Apple lets apps ignore the string, and some do.
- **Windows:** `SendInput` with `KEYEVENTF_UNICODE` (`VK_PACKET`), one event per UTF-16 unit, so an emoji is two.
  Windows blocks input sent to an app running with higher privileges, such as an administrator console.
- **Linux:** no single way across X11 and the Wayland compositors; still to be decided.
- **Streaming:** a game streamed through GeForce NOW or Steam Link only receives keys, so a profile for such a
  game uses `keys`.

## Scripts

Scripts are JavaScript, run by an engine built into Neuron: QuickJS, through the `rquickjs` crate. It compiles
into the app on macOS, Windows and Linux alike, needs nothing installed, and starts fast enough to run on every
key press. Python was considered and dropped: neither macOS nor Windows ships it, and bundling an interpreter
adds tens of megabytes per platform and many libraries to sign. The engine lives in its own crate, outside
`neuron-core`.

### Modules and snippets

- A **module** is a file in the `scripts` folder of Neuron's configuration, such as `chars.js`. Modules are
  shared by all profiles. Their exported functions are called as `<module>.<function>`, such as `chars.next`.
- A **snippet** is the `code` of a `script` action. It is usually one line that calls a module,
  `chars.next(event, "éèêë€")`, and sees `event`, `neuron` and every module by name. It runs as the body of a
  function taking `event`, so its declarations are its own from one press to the next. `await` and promises
  work: what they leave to run is done before the call returns.
- A module keeps its state, its top-level variables, between calls. Switching profiles and reloading the
  configuration from the menu bar reload every module, which clears that state; pausing Neuron unloads them.
- A module that fails to load is left out, and the menu bar shows the error, as it does for a failing call.
  Open [Scripts → Console](../app/desktop/README.md#script-console) for recent messages and errors.
  `console.log` and errors also go to Neuron's standard error.

Use [Scripts → Simuler](../app/desktop/README.md#trying-a-draft) to try an unsaved module
with a sample F13 press. The simulation records intended effects in the console. Shell
commands and timer callbacks are disabled.

### The `neuron` API

| Call                            | Effect                                                                           |
| ------------------------------- | -------------------------------------------------------------------------------- |
| `neuron.type(text)`             | Types text, as the `text` action does.                                           |
| `neuron.press(keys)`            | Presses and releases a combination: `"ctrl+c"`, `"gui+shift+4"`.                 |
| `neuron.hud.list(items, index)` | Shows a row of items, `items[index]` highlighted.                                |
| `neuron.hud.text(message)`      | Shows a short message, which hides itself.                                       |
| `neuron.hud.hide()`             | Hides the HUD.                                                                   |
| `neuron.layer.toggle(id)`       | Not yet: engages or disengages a layer, as a `toggle` layer action.              |
| `neuron.profile.set(id)`        | Puts a profile in use, as the `profile` action does, once the call is over.      |
| `neuron.shell(command)`         | Runs a command with the system shell, without waiting for it.                    |
| `setTimeout`, `clearTimeout`    | Schedules a callback after a delay in milliseconds, or cancels it by ID.         |
| `console.log`                   | Writes to Neuron's log.                                                          |

None of these calls blocks: they queue their effect and return. `neuron.press` takes the modifier names of
shortcuts, which press the left key, and the key names of profiles. It sends exactly its combination, and never
releases a modifier the user is holding.

`setTimeout` treats an omitted delay as zero. If supplied, the delay must be a number.
Strings, `null` and an explicit `undefined` throw a `TypeError`. Negative or nonfinite numbers
count as zero. A finite delay too large for the system clock throws a `RangeError`
without scheduling a callback.
The draft simulator checks the same limits and skips the callback.

The first `neuron.hud.list` call shows the HUD after 180 ms, and the next ones update it at once, so a single
quick press never flashes it. It appears near the bottom of the main screen, above every window, without
taking the focus; making its position a user setting, as for the layer HUD, is not done yet.

### The event: `event`

| Field            | Meaning                                                                |
| ---------------- | ---------------------------------------------------------------------- |
| `event.combo`    | The combination matched, with modifier and key names: `"alt+shift+e"`. |
| `event.input`    | For a script on a layer, the input pressed: `"side_1"`.                |
| `event.device`   | Id of the device the key came from (`"35ef:0012"`), or `null`.         |
| `event.capsLock` | Caps Lock is on.                                                       |
| `event.repeat`   | The press is an auto-repeat.                                           |
| `event.release`  | The shortcut fires on release, or on a double tap.                     |

`event.combo` is `null` for a script on a layer, and `event.input` is `null` for a shortcut. For a release
or double-tap shortcut, `event.combo` is the key alone, such as `"alt"`. A key is named as in profiles; one
without a name goes by its USB usage (`"0x99"`). The numeric keypad's keys are named `num_0` to `num_9`,
`num_period`, `num_plus`, `num_minus`, `num_asterisk`, `num_slash`, `num_enter` and `num_equal`: earlier versions
gave their usage (`"0x5f"` for `num_7`), which shortcut and profile files may still use.

### Runtime rules

- **Off the input thread.** Scripts run on a thread of their own, one call after the other, never on the thread
  that intercepts input: on macOS, an event tap that answers too slowly is disabled by the system.
- **Order kept.** The input thread waits for each call, 100 ms at most, and posts what the call produced right
  after the event it is handling, ahead of every event that follows: the `é` typed when ⌥ is released comes
  before the next letter. A call running longer lets input go on; its output is posted when it is ready, which
  may be after later keys, or even after a profile switch.
- **Bounded.** Module loading, calls and timers are interrupted and reported after a second. The engine's memory
  is capped at 64 MB, and a script can hold at most 1000 timers. A key held on a slow script does not pile up
  calls: its repeats are skipped while a call is still waiting or running.
- **Reset.** Switching profiles and reloading the configuration reload every module, which drops their state and
  pending timers, and hide the HUD; while Neuron is paused, no module is loaded at all. Nothing started under
  one profile reaches the next.
- **Trust.** Scripts have no file or network access; `neuron.shell` is their only way out. Loading a module runs
  its top-level code, so a module or a list of shortcuts that comes from someone else should be shown and
  approved before it is loaded, an approval covering that exact version. Not yet: today Neuron loads every
  module of its `scripts` folder.

## Format

Shortcuts are stored in a file of their own, `shortcuts.json` in Neuron's configuration, apart from profiles:

```json
{
  "shortcuts": [
    { "key": "alt", "on": "release", "action": { "type": "script", "code": "chars.commit()" } },
    {
      "modifiers": ["alt"],
      "key": "e",
      "action": { "type": "script", "code": "chars.next(event, \"éèêë€\")" }
    },
    {
      "modifiers": ["alt", "shift"],
      "key": "e",
      "action": { "type": "script", "code": "chars.next(event, \"ÉÈÊË\")" }
    },
    {
      "key": "f17",
      "profiles": ["desk"],
      "devices": ["35ef:0012"],
      "action": { "type": "text", "text": "(" }
    },
    {
      "modifiers": ["alt"],
      "key": "f17",
      "devices": ["35ef:0012"],
      "action": { "type": "script", "code": "chars.next(event, \"{[<\")" }
    },
    {
      "modifiers": ["ctrl", "alt", "gui"],
      "key": "n",
      "profiles": ["desk"],
      "action": { "type": "script", "code": "neuron.shell(\"open -a Notes\")" }
    }
  ]
}
```

Without the file there are no shortcuts; a file that cannot be read gives none either, and the menu bar says so.
"Recharger les profils et raccourcis" reads it again. In a shortcut, `on` (`"press"` by default, `"release"` or
`"double"`), `modifiers`, `profiles` and `devices` are optional. `desk` is the id of a profile.
`crates/neuron-io/examples` has a complete `shortcuts.json` and `scripts/chars.js`, the maintainer's own, which
rebuild a Hammerspoon setup.

## Example: an accent picker

With the shortcuts above, holding ⌥ and pressing E several times walks through é è ê ë € in the HUD, and
releasing ⌥ types the one shown, through the release shortcut on ⌥. ⌥⇧E, a shortcut of its own, walks through
the capitals the same way, and so does ⌥E while Caps Lock is on. On the Defy, F17 types `(` in the `desk`
profile only, so games still receive it, and ⌥F17 picks among `{ [ <`. The whole picker is this module,
`scripts/chars.js`:

```js
// Cycles through characters: each call to next() moves to the next one, shown in the HUD, and
// commit() types it. Bind next() to shortcuts such as alt+e, and commit() to the release of alt.

let current = null;

export function next(event, chars) {
  // One press, one step: a held key's repeats neither move on nor open a new picker.
  if (event.repeat) return;
  // Two shortcuts can share a combination (one per device) with different characters.
  const id = `${event.combo} ${chars}`;
  if (current?.id === id) {
    current.index = (current.index + 1) % current.list.length;
  } else {
    commit();
    let list = [...chars];
    if (event.capsLock) list = list.map(upper);
    current = { id, list, index: 0 };
  }
  neuron.hud.list(current.list, current.index);
}

export function commit() {
  if (!current) return;
  neuron.type(current.list[current.index]);
  neuron.hud.hide();
  current = null;
}

// "é" gives "É". A character whose capital is longer, such as "ß" ("SS"), stays as it is.
function upper(c) {
  const up = c.toUpperCase();
  return [...up].length === 1 ? up : c;
}
```

## Open questions

- Typing characters on Linux, see [Typing characters](#typing-characters).
- Where the HUD of a script appears by default: next to the text caret, when the focused app exposes it through
  the accessibility API, or at the bottom of the screen.
- Whether `profiles` should also take an "all except" form: a profile created later gets every shortcut that
  applies to all profiles, a game profile included.
- Release triggers for inputs on layers: a script on a layer input runs when the input is pressed.
- Whether `neuron.shell` should give back the command's output.
