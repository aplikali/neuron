import { invoke } from "@tauri-apps/api/core";
import type { DeviceModel, Profile } from "./editor/profile";
import type { Shortcut } from "./editor/shortcuts";

/** Mirrors `neuron_io::DeviceStatus` (serde camelCase). */
/** The profiles in a device's memory, or a keyboard's layers. Neuron's goes in the last slot,
 * `slots`. Numbered from 1. */
export type OnboardStatus = {
  slots: number;
  /** The slot of each profile the device holds. */
  profiles: number[];
  /** The slot of the profile in use. */
  active: number;
  /** The profile in the last slot is Neuron's, as the configuration folder records it. */
  owned: boolean;
  /** The buttons Neuron's profile sets, as they are in the profile in use: `current` is what the
   * button sends (`key:f18`) or what the device does itself (`scroll_left`). On a keyboard, the keys
   * Neuron's layer tells apart, with `role`, what each one does on the default layer, and `sends`,
   * the key it sends in Neuron's layer. */
  items: { input: string; ready: boolean; current: string; role?: string; sends?: string }[];
};

export type DeviceStatus = {
  id: string;
  name: string;
  kind: "mouse" | "keypad" | "keyboard" | "other" | null;
  vendorId: number;
  productId: number;
  firmware: string | null;
  battery: number | null;
  batteryLeft: number | null;
  batteryRight: number | null;
  charging: boolean | null;
  dpi: number | null;
  dpiStage: number | null;
  dpiStages: number[];
  pollingHz: number | null;
  activeLayer: number | null;
  /** What each key position of a keyboard configured on the device (the Defy) sends on its
   * default layer, `null` where the keyboard handles the key itself. Empty when unknown. */
  keys: (string | null)[];
  /** The device's profiles, for a device whose model sets buttons on the device itself. */
  onboard: OnboardStatus | null;
  asleep: boolean;
  error: string | null;
};

export type LayerMode = "hold" | "toggle" | "move_to" | "one_shot";

/** Mirrors `routing::LayerInfo`. */
export type LayerInfo = {
  id: string;
  name: string;
  engagedBy: { mode: LayerMode; device: string; input: string }[];
};

/** Mirrors `PanelState` in `src-tauri/src/lib.rs`. */
export type PanelState = {
  status: "active" | "paused" | "needs_access" | "failed";
  error: string | null;
  paused: boolean;
  active: string | null;
  profiles: { id: string; name: string }[];
  broken: string[];
  shortcutsBroken: boolean;
  scriptError: string | null;
  /** Modules that failed at the last load, with why. */
  moduleErrors: Record<string, string>;
  layers: LayerInfo[];
  /** The layer in effect, while routing runs. */
  currentLayer: string | null;
  /** The layer in effect was picked in the popover. */
  manualLayer: boolean;
};

/** Mirrors `editor::EditorState`. */
/** What Neuron does with a device's profiles (a keyboard's layers) when routing starts, at launch
 * or after a pause, and when it stops, at a pause or when Neuron quits. Numbered from 1. */
export type Switching = {
  start: "neuron" | "keep" | { profile: number };
  stop: "previous" | "keep" | { profile: number };
};

export type EditorState = {
  profiles: { id: string; profile: Profile }[];
  models: { id: string; model: DeviceModel }[];
  /** `null` when `shortcuts.json` could not be read, as `shortcutsError` says. */
  shortcuts: { shortcuts: Shortcut[] } | null;
  shortcutsError: string | null;
  scripts: { name: string; code: string }[];
  /** By device id; a device left out gets `{ start: "neuron", stop: "previous" }`. */
  switching: Record<string, Switching>;
};

export const api = {
  devices: () => invoke<DeviceStatus[]>("devices"),
  /** Writes to the device's memory: only on the user's click. */
  prepareDevice: (id: string, replace: boolean) => invoke<void>("prepare_device", { id, replace }),
  useDeviceProfile: (id: string) => invoke<void>("use_device_profile", { id }),
  removeDeviceProfile: (id: string) => invoke<void>("remove_device_profile", { id }),
  setDeviceSwitching: (id: string, switching: Switching) => invoke<void>("set_device_switching", { id, switching }),
  panelState: () => invoke<PanelState>("panel_state"),
  selectProfile: (id: string) => invoke<void>("select_profile", { id }),
  pickLayer: (id: string) => invoke<void>("pick_layer", { id }),
  togglePause: () => invoke<void>("toggle_pause"),
  reloadConfig: () => invoke<void>("reload_config"),
  openConfigFolder: () => invoke<void>("open_config_folder"),
  openAccessibility: () => invoke<void>("open_accessibility"),
  openMain: () => invoke<void>("open_main"),
  quit: () => invoke<void>("quit_neuron"),
  hidePopover: () => invoke<void>("hide_popover"),
  fitPopover: (height: number) => invoke<void>("fit_popover", { height }),
  editorState: () => invoke<EditorState>("editor_state"),
  saveProfile: (id: string, profile: Profile) => invoke<void>("save_profile", { id, profile }),
  createProfile: (name: string) => invoke<string>("create_profile", { name }),
  deleteProfile: (id: string) => invoke<void>("delete_profile", { id }),
  saveShortcuts: (shortcuts: Shortcut[]) => invoke<void>("save_shortcuts", { shortcuts: { shortcuts } }),
  suspendShortcuts: (suspended: boolean) => invoke<void>("suspend_shortcuts", { suspended }),
  saveScript: (name: string, code: string) => invoke<void>("save_script", { name, code }),
  createScript: (name: string, code: string) => invoke<void>("create_script", { name, code }),
  deleteScript: (name: string) => invoke<void>("delete_script", { name }),
};
