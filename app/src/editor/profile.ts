/** Profiles as stored in the configuration folder (see `docs/layers.md`), and what the editor
 * works out from them. */

import type { LayerMode } from "../api";

export type Action =
  | { type: "keys"; keys: string[] }
  | { type: "media"; media: string }
  | { type: "button"; button: number }
  | { type: "text"; text: string }
  | { type: "script"; code: string }
  | { type: "layer"; mode: LayerMode; layer: string }
  | { type: "disabled" };

export type ActionType = Action["type"];

/** Bindings of one layer: device id → input id → action. */
export type Devices = Record<string, Record<string, Action>>;

export type Layer = { id: string; name: string; devices?: Devices };

export type Profile = { name: string; layers: Layer[] };

/** Mirrors `neuron_core::DeviceModel`. */
export type DeviceModel = {
  name: string;
  inputs: { id: string; label: string; signal?: string }[];
};

/** What `layer` itself binds `input` of `device` to. */
export function own(profile: Profile, layer: number, device: string, input: string): Action | undefined {
  return profile.layers[layer]?.devices?.[device]?.[input];
}

/** What `input` does on `layer`: its own action, or the closest one below. */
export function resolve(
  profile: Profile,
  device: string,
  input: string,
  layer: number,
): { action: Action; from: number } | null {
  for (let i = Math.min(layer, profile.layers.length - 1); i >= 0; i--) {
    const action = own(profile, i, device, input);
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
): Profile {
  const layers = profile.layers.map((l, i) => {
    if (i !== layer) return l;
    const devices: Devices = { ...l.devices };
    const inputs = { ...devices[device] };
    if (action) inputs[input] = action;
    else delete inputs[input];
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

/** `profile` without `layer`, nor the actions that engage it, which would do nothing. */
export function withoutLayer(profile: Profile, layer: string): Profile {
  const layers = profile.layers
    .filter((l) => l.id !== layer)
    .map((l) => {
      const devices: Devices = {};
      for (const [device, inputs] of Object.entries(l.devices ?? {})) {
        const kept = Object.fromEntries(
          Object.entries(inputs).filter(([, a]) => !(a.type === "layer" && a.layer === layer)),
        );
        if (Object.keys(kept).length) devices[device] = kept;
      }
      return { ...l, devices };
    });
  return { ...profile, layers };
}
