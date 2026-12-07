import { invoke } from "@tauri-apps/api/core";
import type { DeviceModel, Profile } from "./editor/profile";
import type { Shortcut } from "./editor/shortcuts";

/** Mirrors `neuron_io::DeviceStatus` (serde camelCase). */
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
  /** The buttons the device's neutral configuration sets on the device itself, as they are now:
   * `current` is what the button sends (`key:f18`) or what the device does itself (`scroll_left`). */
  setup: { input: string; ready: boolean; current: string }[];
  /** What those buttons did before Neuron set them is kept, and can be put back. */
  restorable: boolean;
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
export type EditorState = {
  profiles: { id: string; profile: Profile }[];
  models: { id: string; model: DeviceModel }[];
  /** `null` when `shortcuts.json` could not be read, as `shortcutsError` says. */
  shortcuts: { shortcuts: Shortcut[] } | null;
  shortcutsError: string | null;
  scripts: { name: string; code: string }[];
};

export const api = {
  devices: () => invoke<DeviceStatus[]>("devices"),
  /** Writes to the device's memory: only on the user's click. */
  prepareDevice: (id: string) => invoke<void>("prepare_device", { id }),
  restoreDevice: (id: string) => invoke<void>("restore_device", { id }),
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
