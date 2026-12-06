# Shortcuts and scripts

Status: design, not implemented yet. [layers.md](layers.md) describes what is.

Layers say what each device input does. Shortcuts add actions on key combinations, wherever the keys come
from. Two new actions, `text` and `script`, cover what a fixed list of actions cannot: typing characters the
keyboard layout lacks, picking among several of them, running a command. Neuron ships no feature for one
particular need, such as an accent picker or bracket keys: those are short scripts written by users, like the
[example](#example-an-accent-picker) at the end of this page.

## Shortcuts

A shortcut is a key, with or without modifiers, and the action it triggers. Shortcuts belong to a profile, so a
game profile can have none and send every key as it is.

- **Key.** A position (HID usage), like every key in Neuron. The app records it by capture and shows it with the
  labels of the current keyboard layout.
- **Modifiers.** `ctrl`, `alt`, `shift` and `gui` (⌘ on macOS, the Windows key on Windows). Left and right are
  not told apart. A shortcut can have no modifier (F17 alone).
- **Exact match.** A shortcut matches when exactly its modifiers are held. With `also_with_shift`, it also
  matches with ⇧ held in addition, and the action can tell (`event.shift` in a script).
- **Device filter.** `from` restricts a shortcut to the keys of one device. For the same combination, a
  shortcut with `from` wins over one without.
- **After layers.** Shortcuts match what the layers produce, not raw inputs: if a layer turns a mouse button
  into F17, the F17 shortcut fires, and `from` is checked against the mouse. Shortcuts also see keyboards Neuron
  has no model for, such as a laptop's built-in keyboard.
- **Consumed.** The press that matches a shortcut, its repeats and its release do not reach the focused app.
  Modifiers already held stay as they are.
- **Auto-repeat.** A repeated press runs the action again (`event.repeat` is set for a script).

Two shortcuts with the same combination and the same `from` are a mistake reported by `Profile::problems`.

## Actions

Shortcuts take the actions of layers (`keys`, `media`, `button`, `layer`, `disabled`) and two new ones, which
inputs on layers can use too:

- `text`: types a string, accented characters and emoji included, whatever the keyboard layout. Held, it
  repeats like a key.
- `script`: runs JavaScript, see [Scripts](#scripts).

`text` and `neuron.type` send characters, not keys. Apps running on the computer receive them; a game streamed
through GeForce NOW or Steam Link only receives keys, so a profile for such a game uses `keys`.

How characters are typed depends on the platform:

- **macOS:** a key event carrying a Unicode string (`CGEventKeyboardSetUnicodeString`), posted with no modifier
  flags so that a held ⌥ does not alter it.
- **Windows:** `SendInput` with `KEYEVENTF_UNICODE`.
- **Linux:** no single way across X11 and the Wayland compositors; still to be decided.

## Scripts

Scripts are JavaScript, run by an engine built into Neuron: QuickJS, through the `rquickjs` crate. It compiles
into the app on macOS, Windows and Linux alike, needs nothing installed, and starts fast enough to run on every
key press. Python was considered and dropped: neither macOS nor Windows ships it, and bundling an interpreter
adds tens of megabytes per platform and many libraries to sign.

### Modules and snippets

- A **module** is a file in the `scripts` folder of Neuron's configuration, such as `chars.js`. Modules are
  shared by all profiles. Their exported functions are called as `<module>.<function>`, such as `chars.cycle`.
- A **snippet** is the `code` of a `script` action. It is usually one line that calls a module,
  `chars.cycle(event, "éèêë€")`, and sees `event`, `neuron` and every module by name.
- A module keeps its state, its top-level variables, between calls until it is edited or Neuron restarts.
- A module that fails to load keeps its previous version running, and the app shows the error.

### The `neuron` API

| Call                            | Effect                                                                           |
| ------------------------------- | -------------------------------------------------------------------------------- |
| `neuron.type(text)`             | Types text, as the `text` action does.                                           |
| `neuron.press(keys)`            | Presses and releases a combination, with key names as in profiles: `"ctrl+c"`.   |
| `neuron.hud.list(items, index)` | Shows a row of items, `items[index]` highlighted.                                |
| `neuron.hud.text(message)`      | Shows a short message, which hides itself.                                       |
| `neuron.hud.hide()`             | Hides the HUD.                                                                   |
| `neuron.layer.toggle(id)`       | Engages or disengages a layer of the active profile, as a `toggle` layer action. |
| `neuron.profile.set(name)`      | Switches profile.                                                                |
| `neuron.shell(command)`         | Runs a command with the system shell, without waiting for it.                    |
| `setTimeout`, `clearTimeout`    | As in a browser.                                                                 |
| `console.log`                   | Writes to Neuron's log, shown next to the script editor.                         |

The first `neuron.hud.list` call shows the HUD after 180 ms, and the next ones update it at once, so a single
quick press never flashes it. Where the HUD appears is a user setting, as for the layer HUD.

### The press: `event`

| Field                     | Meaning                                                                     |
| ------------------------- | --------------------------------------------------------------------------- |
| `event.combo`             | The combination pressed, with profile key names: `"alt+shift+e"`.           |
| `event.shift`             | ⇧ was held.                                                                 |
| `event.device`            | Id of the device the press came from: `"35ef:0012"`.                        |
| `event.repeat`            | The press is an auto-repeat.                                                |
| `event.onModifiersUp(fn)` | Calls `fn` once, when one of the modifiers held for this press is released. |
| `event.onRelease(fn)`     | Calls `fn` once, when the key is released.                                  |

`onModifiersUp` calls `fn` right away for a press without modifiers.

### Runtime rules

- **Off the input thread.** Scripts never run on the thread that intercepts input: it consumes the press and
  queues the call. A slow script therefore cannot delay typing, and on macOS an event tap that answers too
  slowly is disabled by the system.
- **One at a time.** Calls run one after the other, in the order of the events that caused them.
- **Order kept.** Keyboard events that arrive while a call is queued or running are held back and posted after
  that call's output, so the `é` typed when ⌥ is released always comes before the next letter. A call that runs
  longer than a short limit, to be tuned around 100 ms, lets them go, so a slow script never freezes the
  keyboard.
- **Limits.** A call running for more than a second is interrupted and reported, and the engine's memory is
  capped.
- **No hidden access.** Scripts have no file or network access; `neuron.shell` is their only way out. Scripts
  are code all the same: the app shows the scripts of a profile or module that comes from someone else before
  enabling them.

## Profile format

Shortcuts are stored in the profile, next to its layers:

```json
{
  "name": "Desk",
  "layers": [{ "id": "base", "name": "Base" }],
  "shortcuts": [
    {
      "modifiers": ["alt"],
      "key": "e",
      "also_with_shift": true,
      "action": { "type": "script", "code": "chars.cycle(event, \"éèêë€\")" }
    },
    { "key": "f17", "from": "35ef:0012", "action": { "type": "text", "text": "(" } },
    {
      "modifiers": ["alt"],
      "key": "f17",
      "from": "35ef:0012",
      "action": { "type": "script", "code": "chars.cycle(event, \"{[<\")" }
    },
    {
      "modifiers": ["ctrl", "alt", "gui"],
      "key": "n",
      "action": { "type": "script", "code": "neuron.shell(\"open -a Notes\")" }
    }
  ]
}
```

`modifiers`, `also_with_shift` and `from` are optional.

## Example: an accent picker

With the shortcuts above, holding ⌥ and pressing E several times walks through é è ê ë € in the HUD, and
releasing ⌥ types the one shown. Adding ⇧ walks through the capitals. On the Defy, F17 types `(` and ⌥F17
picks among `{ [ <`. The whole picker is this module, `scripts/chars.js`:

```js
// Cycles through characters while a shortcut is held: each press moves to the next one, shown in
// the HUD, and releasing the modifiers types it. With shift held too, it cycles through capitals.

let current = null;

export function cycle(event, chars) {
  let list = [...chars];
  if (event.shift) list = list.map(capital).filter(Boolean);
  if (list.length === 0) return;

  if (current && current.combo === event.combo) {
    current.index = (current.index + 1) % list.length;
  } else {
    commit();
    current = { combo: event.combo, list, index: 0 };
    event.onModifiersUp(commit);
  }
  neuron.hud.list(current.list, current.index);
}

function commit() {
  if (!current) return;
  neuron.type(current.list[current.index]);
  neuron.hud.hide();
  current = null;
}

// "é" gives "É". Characters without a single-character capital, such as "€" or "ß", are left out.
function capital(c) {
  const up = c.toUpperCase();
  return up !== c && [...up].length === 1 ? up : null;
}
```

## Open questions

- Typing characters on Linux, see [Actions](#actions).
- Where the HUD of a script appears by default: next to the text caret, when the focused app exposes it through
  the accessibility API, or at the bottom of the screen.
- Shortcuts shared by every profile, in addition to those of each profile.
- Whether `neuron.shell` should give back the command's output.
