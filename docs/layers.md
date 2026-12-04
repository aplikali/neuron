# Layers

Neuron manages layers itself instead of storing them on each device. Devices keep a neutral configuration in
which every physical input sends a distinct event; Neuron intercepts those events and decides what each one
does according to the active profile. Layers are global: one layer covers every device, so an input on one
device can change what the inputs of another device do (a Razer-style Hypershift across devices).

Code: `crates/neuron-core/src/profile.rs` (the configuration) and `crates/neuron-core/src/layer_engine.rs`
(the runtime).

## Concepts

- **Profile:** an ordered list of layers, from bottom to top. The first one is the base layer. Profiles are
  switched manually for now.
- **Layer:** an id, a name, and for each device the inputs it defines. A layer can define as many or as few
  inputs as needed.
- **Device:** identified by a stable `DeviceId` chosen by the I/O layer, such as `1532:00e8` (USB vendor and
  product ids).
- **Input:** one physical input of a device, written `key:<name>`, `button:<n>`, `wheel:<up|down|left|right>`
  or `stick:<up|down|left|right>`. Keys are the HID usages the device sends in its neutral configuration;
  mouse buttons use HID numbering (1 left, 2 right, 3 middle, 4 back, 5 forward).
- **Action:** what an input does on a layer:
  - `keys`: press keys in order (modifiers first), release them in reverse order;
  - `button`: a mouse button;
  - `layer`: engage a layer (see the modes below);
  - `disabled`: do nothing.

  An input with no action on a layer is **transparent**. `disabled` is not transparent: it hides what the
  layers below define.

## Resolution

The base layer is always engaged. Other layers are engaged by layer actions. The **layer in effect** is the
highest engaged layer, by position in the profile.

What an input does on the layer in effect: its action on that layer, or, if it is transparent there, its action
on the layer right below, and so on down to the base layer. Inheritance follows the order of the layers,
whether the layers below are engaged or not, so the editor can show exactly what every input does on every
layer. An input defined on no layer down to the base keeps its native behavior: its event is passed through
unchanged, so an empty profile leaves every device working as usual.

## Layer modes

| Mode       | Effect                                                                                       |
| ---------- | -------------------------------------------------------------------------------------------- |
| `hold`     | The layer is engaged while the input is held.                                                |
| `toggle`   | Each press engages or disengages the layer.                                                  |
| `move_to`  | Disengages every layer, then engages this one. Moving to the base layer goes back to it.     |
| `one_shot` | The layer is engaged for the next press that is not itself a layer action, then disengaged.  |

Engaging the base layer with `hold`, `toggle` or `one_shot` has no effect. Actions refer to layers by id, so
layers can be reordered without breaking them; an action that refers to a missing layer does nothing and is
reported by `Profile::problems`.

## Runtime rules

- **A release undoes its own press.** The engine remembers what each press did and its release undoes exactly
  that, even if the layer in effect changed in between. Keys and layers never get stuck.
- **Shared outputs.** When several held inputs produce the same key or button, it goes up when the last of them
  is released.
- **Auto-repeat.** A repeated press of a held input repeats the last key of its action.
- **Wheel inputs** are pressed and released at once by the platform layer.
- **Reset.** Disabling Neuron or switching profiles releases every output the engine holds and goes back to the
  base layer. Inputs still physically held are then ignored until released, except those that were passed
  through.
- When Neuron is not running or is disabled, devices behave according to their neutral configuration.

## Profile format

Profiles are stored as JSON:

```json
{
  "name": "Default",
  "layers": [
    {
      "id": "base",
      "name": "Base",
      "devices": {
        "1532:00e8": {
          "key:f19": { "type": "layer", "mode": "hold", "layer": "hypershift" },
          "button:4": { "type": "keys", "keys": ["left_shift", "1"] }
        }
      }
    },
    {
      "id": "hypershift",
      "name": "Hypershift",
      "devices": {
        "1532:00e8": { "key:1": { "type": "keys", "keys": ["f1"] } },
        "35ef:0012": { "key:q": { "type": "disabled" } }
      }
    }
  ]
}
```

## Planned

- Tap/hold: one input sends an action when tapped and engages a layer when held. Telling a tap from a hold
  delays the tap action, so it is opt-in.
- More actions: macros, character cycles with a preview (replacing Hammerspoon accent cycling), DPI, profile
  switching.
- An optional "inherits from" setting per layer, defaulting to the layer below.
- Automatic profile switching.
- On-screen indication of the layer in effect (HUD and menu bar icon).
