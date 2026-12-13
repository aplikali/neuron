import { invoke } from "@tauri-apps/api/core";
import type { DeviceModel, Profile } from "./editor/profile";
import type { Shortcut } from "./editor/shortcuts";

/** Mirrors `neuron_io::DeviceStatus` (serde camelCase). */
/** The profiles in a device's memory, or a keyboard's layers. Numbered from 1. */
export type OnboardStatus = {
  slots: number;
  /** The slot of each profile the device holds. */
  profiles: number[];
  /** The slot of the profile in use. */
  active: number;
  /** The buttons the model knows the device's number of, as the profile in use sets them: `current`
   * is what one sends (`key:f18`) or what the device does itself (`scroll_left`), `action` the
   * action itself, null when unreadable. Neuron tells the button by `signal`, null when it does not
   * see it; `shares` is another input that sends the same, at times at least: the one Neuron takes
   * it for, if any. `revealable`: `api.revealInput` can make it send the model's signal. None on a
   * keyboard. */
  items: {
    input: string;
    current: string;
    action: RazerAction | null;
    signal: string | null;
    shares: string | null;
    revealable: boolean;
  }[];
  /** What each button does in the profile in use, on both layers, as `api.razerButtons` reads a
   * profile: the device page shows it without asking the device again. Empty when a button did not
   * answer, and on a keyboard. */
  buttons: ProfileButtons["buttons"];
};

export type DeviceStatus = {
  /** The physical unit (`razer:PM2414H26300793`), which profiles and settings name, or the
   * connection for a device whose serial number Neuron does not read. */
  id: string;
  /** What the device is connected by (`1532:00aa`): its model and drawing go by it. */
  connection: string;
  serial: string | null;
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
  /** The same for each of the keyboard's layers, in order, as the keyboard plays it on top of the
   * layers on now. Empty when unknown, and with the keyboard's built-in layers on. */
  layerKeys: (string | null)[][];
  /** The device's profiles, for a device whose model sets buttons on the device itself. */
  onboard: OnboardStatus | null;
  asleep: boolean;
  /** Connected over Bluetooth, where a Razer mouse answers through its own service: no DPI commands,
   * and its first profile is never deleted. */
  bluetooth: boolean;
  error: string | null;
};

export type LayerMode = "hold" | "toggle" | "move_to" | "one_shot";

/** What a key of a Dygma keyboard's keymap does: mirrors `neuron_devices::defy::KeymapKey`. */
export type KeymapKey =
  | { type: "keys"; keys: string[] }
  | { type: "layer"; layer: number; mode: LayerMode }
  | { type: "media"; media: string }
  /** One of the superkeys or macros the keyboard holds, numbered from 1. */
  | { type: "superkey"; number: number }
  | { type: "macro"; number: number }
  | { type: "transparent" }
  | { type: "disabled" }
  | { type: "special"; code: number; kind: "dual_use" | "one_shot" | "led" | "other" };

/** Mirrors `neuron_io::KeymapStatus`. */
export type KeymapStatus = {
  /** Each layer's keys, by position (`row × 16 + column`). */
  layers: KeymapKey[][];
  /** The layer the keyboard starts on, numbered from 1. */
  default: number;
  /** Each superkey's gestures: pressed, held, pressed then held, pressed twice, pressed twice then
   * held; `null` where it does nothing. */
  superkeys: (KeymapKey | null)[][];
  /** What each macro types, in order. */
  macros: KeymapKey[][];
};

/** What a button of a Razer device does, as the device holds it: mirrors
 * `neuron_devices::razer::mapping::Action`. */
export type RazerAction =
  | { type: "disabled" }
  /** 1 left, 2 right, 3 middle, 4 back, 5 forward, 9 and 10 the wheel up and down, 0x68 and 0x69
   * left and right. */
  | { type: "mouse_button"; button: number }
  /** `modifiers`: 0x01 left Control, 0x02 left Shift, 0x04 left Option, 0x08 left Command, 0x10 to
   * 0x80 the right ones. */
  | { type: "key"; modifiers: number; key: string }
  | { type: "media"; media: string }
  /** 1 the next stage, 2 the previous one, 6 the next one, back to the first after the last. */
  | { type: "dpi"; step: number }
  /** This DPI while the button is held. */
  | { type: "dpi_clutch"; x: number; y: number }
  /** 3 the previous profile, 4 the next one. */
  | { type: "profile"; step: number }
  | { type: "hypershift" }
  /** 0x68 left, 0x69 right. */
  | { type: "side_scroll"; direction: number; interval: number }
  | { type: "scroll_mode" }
  | { type: "unknown"; kind: number; data: number[] };

/** Mirrors `neuron_io::ProfileButtons`: one profile of a Razer device, each button on both layers. */
export type ProfileButtons = {
  profile: number;
  buttons: { button: number; normal: RazerAction; hypershift: RazerAction }[];
};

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
  /** The names the user gave devices, by device id. */
  deviceNames: Record<string, string>;
};

/** Mirrors `editor::EditorState`. */
/** What Neuron does with a device's profiles (a keyboard's layers) when routing starts, at launch
 * or after a pause, and when it stops, at a pause or when Neuron quits. Numbered from 1. */
export type Switching = {
  start: "keep" | { profile: number };
  stop: "previous" | "keep" | { profile: number };
};

export type EditorState = {
  profiles: { id: string; profile: Profile }[];
  /** By connection, and by each unit Neuron has met. */
  models: { id: string; model: DeviceModel }[];
  /** The connection each unit Neuron has met was last seen on, which its drawing goes by. */
  units: Record<string, string>;
  /** `null` when `shortcuts.json` could not be read, as `shortcutsError` says. */
  shortcuts: { shortcuts: Shortcut[] } | null;
  shortcutsError: string | null;
  scripts: { name: string; code: string }[];
  /** By device id; a device left out gets `{ start: "keep", stop: "previous" }`. */
  switching: Record<string, Switching>;
  /** The names given to a keyboard's own layers, by device id, then layer number from 1. */
  layerNames: Record<string, Record<string, string>>;
  /** The names the user gave devices, by device id. */
  deviceNames: Record<string, string>;
};

export const api = {
  /** Every connected device, or only the one `id` names: none when it is gone. */
  devices: (id?: string) => invoke<DeviceStatus[]>("devices", { id: id ?? null }),
  /** What Neuron last read of each device, without asking any: none before its first read ends. */
  knownDevices: () => invoke<DeviceStatus[]>("known_devices"),
  /** Puts the device on its profile `profile` (a keyboard on its layer), numbered from 1. Writes
   * nothing to its memory. */
  setDeviceProfile: (id: string, profile: number) => invoke<void>("set_device_profile", { id, profile }),
  setDeviceSwitching: (id: string, switching: Switching) => invoke<void>("set_device_switching", { id, switching }),
  /** Names layer `layer` (from 1) of a keyboard, or profile `layer` of a mouse; an empty name removes it. */
  setLayerName: (id: string, layer: number, name: string) => invoke<void>("set_layer_name", { id, layer, name }),
  /** Names a device; an empty name gives it back its model's. */
  setDeviceName: (id: string, name: string) => invoke<void>("set_device_name", { id, name }),
  keymap: (id: string) => invoke<KeymapStatus>("keymap", { id }),
  /** What each macro of a Dygma keyboard types, numbered from 1 in this order. */
  keyboardMacros: (id: string) => invoke<KeymapKey[][]>("keyboard_macros", { id }),
  /** What each button of a Razer device does in `profile`, on both layers. */
  razerButtons: (id: string, profile: number) => invoke<ProfileButtons>("razer_buttons", { id, profile }),
  /** Writes to the device's memory: only when the user saves. Writes the buttons the user changed,
   * each with the action read there: a button that changed on the device since is not overwritten. */
  saveRazerButtons: (
    id: string,
    profile: number,
    changes: { button: number; hypershift: boolean; was: RazerAction; action: RazerAction }[],
  ) => invoke<ProfileButtons>("save_razer_buttons", { id, profile, changes }),
  /** Writes to the device's memory: only on the user's click. Makes `input`, a button the Razer
   * device handles itself, send its key in `profile`, the profile in use, so that Neuron sees it.
   * Nothing is written when the device is on another profile, or the button does something else
   * than `action` (`OnboardStatus.items`), as the page read them. */
  revealInput: (id: string, input: string, profile: number, action: RazerAction) =>
    invoke<void>("reveal_input", { id, input, profile, action }),
  /** Writes to the device's memory: only on the user's click. Returns the new profile's slot. */
  createDeviceProfile: (id: string) => invoke<number>("create_device_profile", { id }),
  /** Writes to the device's memory: only on the user's click. */
  deleteDeviceProfile: (id: string, slot: number) => invoke<void>("delete_device_profile", { id, slot }),
  /** Writes to the keyboard's memory: only when the user saves. Writes the keys the user changed,
   * each with the key read there: a key that changed on the keyboard since is not overwritten. */
  saveKeymap: (id: string, changes: { layer: number; position: number; was: KeymapKey; key: KeymapKey }[]) =>
    invoke<KeymapStatus>("save_keymap", { id, changes }),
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
