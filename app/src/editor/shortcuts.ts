/** Shortcuts as stored in `shortcuts.json` (see `docs/shortcuts-and-scripts.md`). */

import { isModifier, keyLabel, mainKey } from "./keys";
import type { Action } from "./profile";

export type Modifier = "ctrl" | "alt" | "shift" | "gui";

export type Shortcut = {
  modifiers?: Modifier[];
  /** A key name, as in profiles: `"e"`, `"f17"`, `"left_alt"` for a release of ⌥. */
  key: string;
  /** `double`: two taps of the key alone, firing on the second release. */
  on?: "press" | "release" | "double";
  /** Profile ids; left out, every profile. */
  profiles?: string[];
  /** Device ids; left out, every device. */
  devices?: string[];
  action: Action;
};

/** Modifiers in the order a combination shows them: name, symbol, key on the left side. */
export const SHORTCUT_MODIFIERS: [Modifier, string, string][] = [
  ["ctrl", "⌃", "left_control"],
  ["alt", "⌥", "left_alt"],
  ["shift", "⇧", "left_shift"],
  ["gui", "⌘", "left_gui"],
];

const FAMILIES: Record<string, Modifier> = { control: "ctrl", alt: "alt", shift: "shift", gui: "gui" };

/** The shortcut modifier a modifier key stands for, on either side. */
function family(key: string): Modifier | null {
  const m = /^(?:left|right)_(control|alt|shift|gui)$/.exec(key);
  return m ? FAMILIES[m[1]] : null;
}

/** What a shortcut shows on its caps: modifiers, then its key; a double tap shows its key twice. */
export function comboCaps(shortcut: Shortcut): string[] {
  if (shortcut.on === "double") return [keyLabel(shortcut.key), keyLabel(shortcut.key)];
  const mods = SHORTCUT_MODIFIERS.filter(([m]) => shortcut.modifiers?.includes(m)).map(([, symbol]) => symbol);
  return [...mods, keyLabel(shortcut.key)];
}

/** Keys captured or picked, as a shortcut's key and modifiers. A modifier alone is the key. */
export function comboOf(keys: string[]): { key: string; modifiers: Modifier[] } | null {
  const key = mainKey(keys) ?? (keys.length === 1 ? keys[0] : null);
  if (!key) return null;
  if (isModifier(key)) return { key, modifiers: [] };
  const modifiers = SHORTCUT_MODIFIERS.map(([m]) => m).filter((m) => keys.some((k) => k !== key && family(k) === m));
  return { key, modifiers };
}

/** A shortcut's combination as a `keys` action, for the key list. */
export function comboAction(shortcut: Shortcut): Action {
  const mods = SHORTCUT_MODIFIERS.filter(([m]) => shortcut.modifiers?.includes(m)).map(([, , key]) => key);
  return { type: "keys", keys: [...mods, shortcut.key] };
}

/** `shortcut` without the fields that hold their default value, as the file would have it. */
export function tidy(shortcut: Shortcut): Shortcut {
  const next: Shortcut = { ...shortcut };
  if (!next.modifiers?.length || (next.on && next.on !== "press")) delete next.modifiers;
  if (next.on === "press") delete next.on;
  if (!next.profiles) delete next.profiles;
  if (!next.devices) delete next.devices;
  return next;
}
