/** Profiles as stored in the configuration folder (see `docs/layers.md`), and what the editor
 * works out from them. */

import type { LayerMode } from "../api";

export type Action =
  | { type: "keys"; keys: string[] }
  | { type: "media"; media: string }
  | { type: "button"; button: number }
  | { type: "scroll"; direction: Direction }
  | { type: "text"; text: string }
  | { type: "script"; code: string }
  | { type: "layer"; mode: LayerMode; layer: string }
  | { type: "profile"; profile: string }
  | { type: "device"; device: string; command: DeviceCommand }
  | { type: "disabled" };

export type ActionType = Action["type"];

/** What a `device` action asks of its device, which can be any device, not only the one the input
 * belongs to. Profiles and layers are numbered from 1, as the devices' own software does. */
export type DeviceCommand =
  | { type: "dpi"; step: DpiStep }
  | { type: "dpi_hold"; dpi: number }
  | { type: "profile"; profile: number }
  | { type: "layer"; layer: number; mode: LayerMode }
  /** Plays one of a Dygma keyboard's macros: the keyboard types it. */
  | { type: "macro"; number: number };

/** A way to turn the mouse wheel: `left` and `right` for a horizontal wheel or a tilt. */
export type Direction = "up" | "down" | "left" | "right";

/** A move through the DPI stages of a mouse: `up` and `down` stop at the ends, `cycle` wraps. */
export type DpiStep = "up" | "down" | "cycle";

/** Bindings of one layer: device id → input id → action. */
export type Devices = Record<string, Record<string, Action>>;

export type Layer = { id: string; name: string; devices?: Devices };

export type Profile = { name: string; layers: Layer[] };

/** Mirrors `neuron_core::DeviceModel`. */
export type DeviceModel = {
  name: string;
  /** `onboard`: the device's own number for a button it handles itself at the factory, which sends
   * `signal` only where the profile in use makes it. `button`: its number in the device's profiles. */
  inputs: { id: string; label: string; signal?: string; onboard?: number; button?: number }[];
};

/** Profile names by id, for actions that name a profile. The editor keeps it up to date. */
export const profileNames = new Map<string, string>();

/** What `layer` itself binds `input` of `device` to. */
export function own(
  profile: Profile,
  layer: number,
  device: string,
  input: string,
  signal?: string,
): Action | undefined {
  // Same precedence as Profile::binding_input, including profiles with legacy button IDs.
  const bindings = profile.layers[layer]?.devices?.[device];
  return bindings?.[signal ?? input] ?? bindings?.[input];
}

/** What `input` does on `layer`: its own action, or the closest one below. */
export function resolve(
  profile: Profile,
  device: string,
  input: string,
  layer: number,
  signal?: string,
): { action: Action; from: number } | null {
  for (let i = Math.min(layer, profile.layers.length - 1); i >= 0; i--) {
    const action = own(profile, i, device, input, signal);
    if (action) return { action, from: i };
  }
  return null;
}

/** `profile` with `input` of `device` bound to `action` on `layer`, or unbound. */
export function withAction(
  profile: Profile,
  layer: number,
  device: string,
  input: string,
  action: Action | null,
  signal?: string,
): Profile {
  const layers = profile.layers.map((l, i) => {
    if (i !== layer) return l;
    const devices: Devices = { ...l.devices };
    const inputs = { ...devices[device] };
    const key = signal ?? input;
    if (key !== input && (!action || !inputs[key])) delete inputs[input];
    if (action) inputs[key] = action;
    else delete inputs[key];
    if (Object.keys(inputs).length) devices[device] = inputs;
    else delete devices[device];
    return { ...l, devices };
  });
  return { ...profile, layers };
}

/** Every device the profile binds an input of. */
export function boundDevices(profile: Profile): string[] {
  return [...new Set(profile.layers.flatMap((l) => Object.keys(l.devices ?? {})))];
}

/** Every input of `device` the profile binds, on any layer. */
export function boundInputs(profile: Profile, device: string): string[] {
  return [...new Set(profile.layers.flatMap((l) => Object.keys(l.devices?.[device] ?? {})))].sort();
}

/** An unused layer id. */
export function newLayerId(profile: Profile): string {
  for (let n = profile.layers.length; ; n++) {
    const id = `layer-${n}`;
    if (!profile.layers.some((l) => l.id === id)) return id;
  }
}

/** `profile` without the layer at `index`. The actions that engage it would do nothing, so they go
 * too, unless another layer has the same id (two layers may, in a file written by hand). */
export function withoutLayer(profile: Profile, index: number): Profile {
  const gone = profile.layers[index]?.id;
  const kept = profile.layers.filter((_, i) => i !== index);
  if (kept.some((l) => l.id === gone)) return { ...profile, layers: kept };
  const layers = kept.map((l) => {
    const devices: Devices = {};
    for (const [device, inputs] of Object.entries(l.devices ?? {})) {
      const bindings = Object.entries(inputs).filter(([, a]) => !(a.type === "layer" && a.layer === gone));
      if (bindings.length) devices[device] = Object.fromEntries(bindings);
    }
    return { ...l, devices };
  });
  return { ...profile, layers };
}
