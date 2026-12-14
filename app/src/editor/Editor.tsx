import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, type DeviceStatus, type EditorState, type PanelState, type Switching } from "../api";
import { Icon } from "../icons";
import { layerColor, monogram, tile } from "../shared";
import { deviceLoader } from "../scanning";
import { readDevice, useWaking } from "../waking";
import { Board, CapButton, capState, type Selection } from "./Board";
import { awaitsSetup, modelAsSet, setupNote } from "./onboard";
import { ActiveProfile, DeviceSwitching } from "./DeviceSwitching";
import { KeymapEditor } from "./KeymapEditor";
import { RazerEditor } from "./RazerEditor";
import { useFit } from "./fit";
import { LayerNames, givenName } from "./layerNames";
import { drawingOf, inputLabel, signalOf } from "./drawings";
import { InputInspector, LayerSummary, pickKey, toggleModifier } from "./Inspector";
import { Legend } from "./Legend";
import { KeyPicker } from "./KeyPicker";
import { useCapture } from "./capture";
import {
  boundDevices,
  boundInputs,
  newLayerId,
  own,
  profileNames,
  withAction,
  withoutLayer,
  type Action,
  type DeviceModel,
  type Profile,
} from "./profile";
import {
  UnitConnections,
  connectionOf,
  deviceIcon,
  deviceId,
  isDefy,
  lowestBattery,
  namedByConnection,
  namesApart,
  shortName,
} from "./device";
import { Rail, LOW, type Section } from "./Rail";
import { ScriptsPanel } from "./ScriptsPanel";
import { ShortcutsPanel } from "./ShortcutsPanel";
import type { Shortcut } from "./shortcuts";
import { ConfirmItem, Rename, Switcher } from "./Switcher";
import "./editor.css";

/** Typing in a field saves this long after the last change. */
const TYPING_MS = 500;

/** A device without a drawing: the inputs the profile binds, in a row. */
function InputList({
  device,
  inputs,
  name,
  note,
  model,
  profile,
  layer,
  selection,
  onSelect,
}: {
  device: string;
  inputs: string[];
  name: string;
  /** Why these inputs are listed rather than drawn. */
  note: string;
  model: DeviceModel | undefined;
  profile: Profile;
  layer: number;
  selection: Selection | null;
  onSelect: (selection: Selection) => void;
}) {
  return (
    <div className="dev">
      <div
        className="plain"
        style={{ gridTemplateColumns: `repeat(${Math.max(1, Math.min(4, inputs.length))}, 64px)` }}
      >
        {inputs.map((input) => {
          const label = inputLabel(input, model, undefined);
          return (
            <div key={input} className="pin">
              <CapButton
                cap={{ w: 48, h: 44, label }}
                state={capState(profile, device, input, signalOf(input, model), layer, false)}
                selected={selection?.device === device && selection.input === input}
                onSelect={() => onSelect({ device, input })}
              />
              <span>{label}</span>
            </div>
          );
        })}
      </div>
      <div className="devlab">
        {name && <b>{name}</b>}
        <span>{note}</span>
      </div>
    </div>
  );
}

function Battery({ label, level, charging }: { label?: string; level: number; charging?: boolean | null }) {
  return (
    <span className={`chip ${level <= LOW ? "low" : level < 35 ? "mid" : ""}`}>
      {label && <b>{label}</b>}
      {level} %{charging && " ⚡︎"}
    </span>
  );
}

/** A profile that binds nothing: a drawing shows what each input sends without Neuron. */
const NEUTRAL: Profile = { name: "", layers: [{ id: "base", name: "Base" }] };

function DevicePanel({
  device,
  devices,
  model,
  onSelect,
  onChanged,
  onRefresh,
  switching,
  onSwitching,
  onRename,
  names,
  onName,
  saveError,
  fresh,
}: {
  device: DeviceStatus | undefined;
  devices: DeviceStatus[];
  model: DeviceModel | undefined;
  onSelect: (id: string) => void;
  /** Neuron wrote to the device: read it again. */
  onChanged: () => void;
  /** Reads the device's status again, alone. */
  onRefresh: () => void;
  /** What Neuron does with the device's profiles when it starts and stops. */
  switching: Switching | undefined;
  onSwitching: (switching: Switching) => void;
  /** Names layer `n` (from 1) of a keyboard, or profile `n` of a mouse; an empty name removes it. */
  onRename: (n: number, name: string) => void;
  /** The names the user gave devices, by device id. */
  names: Record<string, string>;
  /** Names a device; an empty name gives it back its model's. */
  onName: (device: string, name: string) => void;
  /** Why the last save failed: a name, a setting. */
  saveError: string | null;
  /** The window read the devices itself, rather than showing what Neuron read last. */
  fresh: boolean;
}) {
  // The name being typed, while the device is renamed.
  const [draft, setDraft] = useState<string | null>(null);
  const shownId = device && deviceId(device);
  useEffect(() => setDraft(null), [shownId]);
  if (!device) {
    return (
      <section className="dp">
        <div className="drag" data-tauri-drag-region />
        <p className="empty">Aucun appareil Razer ou Dygma n’est connecté.</p>
      </section>
    );
  }
  const modelName = (d: DeviceStatus) => drawingOf(d.connection, d)?.short ?? shortName(d.name);
  const nameApart = namesApart(devices.map(deviceId), (id) => {
    const d = devices.find((d) => deviceId(d) === id);
    return names[id] || (d ? modelName(d) : id);
  });
  const name = (d: DeviceStatus) => nameApart(deviceId(d));
  const notice = saveError && <p className="save-error">Impossible d’enregistrer : {saveError}</p>;
  const drawing = drawingOf(device.connection, device);
  const rows: [string, string][] = [
    ["Identifiant", deviceId(device)],
    ...(device.firmware ? ([["Firmware", device.firmware]] as [string, string][]) : []),
    ...(device.dpi !== null ? ([["DPI", device.dpi.toLocaleString("fr-FR")]] as [string, string][]) : []),
    ...(device.dpiStages.length
      ? ([["Paliers DPI", device.dpiStages.map((v) => v.toLocaleString("fr-FR")).join(" · ")]] as [string, string][])
      : []),
    ...(device.pollingHz !== null ? ([["Fréquence", `${device.pollingHz} Hz`]] as [string, string][]) : []),
    // A keyboard whose layers Neuron cannot switch (`ActiveProfile`): only shown, by the firmware's
    // number, from 1, which counts the keyboard's built-in layers too, and so names none.
    ...(device.activeLayer !== null && !device.onboard
      ? ([["Layer actif", String(device.activeLayer + 1)]] as [string, string][])
      : []),
  ];
  const lead = (
    <span className="lead dev">
      <Icon name={deviceIcon(device)} />
    </span>
  );
  const switcher =
    draft !== null ? (
      <Rename
        lead={lead}
        value={draft}
        onChange={setDraft}
        onDone={() => {
          setDraft(null);
          // The model's name is no name of its own.
          const given = draft.trim() === modelName(device) ? "" : draft.trim();
          if (given !== (names[deviceId(device)] ?? "")) onName(deviceId(device), given);
        }}
      />
    ) : (
      <Switcher lead={lead} title={name(device)}>
        {(close) => (
          <>
            {devices.map((d) => {
              const level = lowestBattery(d);
              const on = deviceId(d) === deviceId(device);
              return (
                <button
                  key={d.id}
                  className={`opt ${on ? "on" : ""}`}
                  onClick={() => {
                    onSelect(deviceId(d));
                    close();
                  }}
                >
                  <span className="mini dev">
                    <Icon name={deviceIcon(d)} />
                  </span>
                  <span className="nm">{name(d)}</span>
                  {d.error ? (
                    <span className="lvl warn">erreur</span>
                  ) : (
                    level !== null && (
                      <span className={`lvl ${level <= LOW ? "low" : level < 35 ? "mid" : ""}`}>{level} %</span>
                    )
                  )}
                  {on && (
                    <span className="ck">
                      <Icon name="check" />
                    </span>
                  )}
                </button>
              );
            })}
            <div className="msep" />
            <button
              className="opt"
              onClick={() => {
                close();
                setDraft(names[deviceId(device)] || modelName(device));
              }}
            >
              <span className="nm">Renommer « {name(device)} »</span>
            </button>
          </>
        )}
      </Switcher>
    );
  const chips = (
    <span className="chips">
      {device.battery !== null && <Battery level={device.battery} charging={device.charging} />}
      {device.batteryLeft !== null && <Battery label="G" level={device.batteryLeft} />}
      {device.batteryRight !== null && <Battery label="D" level={device.batteryRight} />}
      {/* A device over Bluetooth whose battery was not read is no wired one either. */}
      {device.battery === null && device.batteryLeft === null && !device.bluetooth && (
        <span className="chip">{device.asleep ? "En veille" : "Filaire"}</span>
      )}
    </span>
  );
  const cards = (
    <>
      <div className="card">
        <div className="rows">
          {rows.map(([k, v]) => (
            <div key={k} className="r">
              <span>{k}</span>
              <b>{v}</b>
            </div>
          ))}
          <ActiveProfile key={deviceId(device)} device={device} onChanged={onChanged} />
        </div>
        {device.error && (
          <p className="hint warn">
            {device.asleep ? "L’appareil est en veille : bouge-le pour le réveiller." : device.error}
          </p>
        )}
      </div>
      <DeviceSwitching device={device} switching={switching} onChange={onSwitching} />
    </>
  );
  if (isDefy(device)) {
    // The Defy: its layers, to edit, as the profiles are. Its own editor for each keyboard, drafts
    // included.
    return (
      <KeymapEditor
        key={deviceId(device)}
        device={device}
        deviceName={name(device)}
        switcher={switcher}
        chips={chips}
        info={cards}
        notice={notice}
        onRename={onRename}
        onSaved={onChanged}
      />
    );
  }
  if (model?.inputs.some((input) => input.button !== undefined)) {
    // A Razer device whose buttons Neuron knows: its profiles, to edit, as the Defy's layers are.
    return (
      <RazerEditor
        key={deviceId(device)}
        device={device}
        deviceName={name(device)}
        model={model}
        drawing={drawing}
        switcher={switcher}
        chips={chips}
        info={cards}
        notice={notice}
        onRename={onRename}
        onChanged={onChanged}
        onRefresh={onRefresh}
        stale={!fresh && namedByConnection(device)}
      />
    );
  }
  return (
    <section className="dp">
      <header className="shead" data-tauri-drag-region>
        {switcher}
        {chips}
      </header>
      {notice}
      <div className="dbody">
        {drawing && (
          <div className="hero">
            <Board
              device={deviceId(device)}
              drawing={drawing}
              profile={NEUTRAL}
              layer={0}
              signals={(input) => (awaitsSetup(input, device) ? undefined : signalOf(input, model))}
              selection={null}
              onSelect={() => {}}
            />
            <p className="hint">Ce que chaque entrée envoie sans Neuron.</p>
          </div>
        )}
        <div className="dcol">
          {cards}
          <p className="hint">
            {device.kind === "keypad"
              ? "Ce pavé ne garde pas de réglages pour ses touches : elles se règlent dans les profils de Neuron."
              : "Les réglages de l’appareil (DPI, fréquence) arrivent dans une prochaine version."}
          </p>
        </div>
      </div>
    </section>
  );
}

export default function Editor() {
  const [data, setData] = useState<EditorState | null>(null);
  const [panel, setPanel] = useState<PanelState | null>(null);
  const [devices, setDevices] = useState<DeviceStatus[]>([]);
  const [section, setSection] = useState<Section>("profiles");
  const [profileId, setProfileId] = useState<string | null>(null);
  const [deviceKey, setDeviceKey] = useState<string | null>(null);
  const [deskKey, setDeskKey] = useState<string | null>(null);
  /** The layer of each keyboard the profile editor draws, by device id, numbered from 1: the
   * keyboard's active layer until the user picks one. */
  const [keyboardLayers, setKeyboardLayers] = useState<Record<string, number>>({});
  const [renaming, setRenaming] = useState<"profile" | "layer" | null>(null);
  const [layer, setLayer] = useState(0);
  const [selection, setSelection] = useState<Selection | null>(null);
  const [picker, setPicker] = useState(false);
  const [recording, setRecording] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const timers = useRef(new Map<string, number>());
  /** Saves waiting to run, by what they save: `profile:<id>`, `shortcuts` or `script:<name>`. */
  const pending = useRef(new Map<string, () => Promise<void>>());
  /** Saves running, which quitting waits for too. */
  const running = useRef(new Map<string, Promise<void>>());
  /** Counts the reloads of the configuration: editors holding text of their own start again. */
  const [generation, setGeneration] = useState(0);
  const deskBox = useRef<HTMLDivElement>(null);
  const desk = useRef<HTMLDivElement>(null);

  const loadData = useCallback(() => {
    api.editorState().then(setData, (e) => setError(String(e)));
  }, []);
  const loadPanel = useCallback(() => {
    api.panelState().then(setPanel, () => {});
  }, []);
  /** Whether the window read the devices itself, rather than showing what Neuron read last. */
  const [fresh, setFresh] = useState(false);
  const loadDevices = useMemo(
    () =>
      deviceLoader((list, read) => {
        setDevices(list);
        if (read) setFresh(true);
      }),
    [],
  );
  useWaking(devices, setDevices);
  // The device page stays on the device it shows while the list changes around it, as when the
  // window's own read lists the devices in another order, or one more: what the user edits stays.
  useEffect(() => {
    if (section === "devices" && deviceKey === null && devices.length > 0) setDeviceKey(deviceId(devices[0]));
  }, [section, deviceKey, devices]);

  // Start on the active profile; fall back on it when the edited profile goes away.
  useEffect(() => {
    if (!data || !panel) return;
    if (!data.profiles.some((p) => p.id === profileId)) {
      const first = data.profiles.find((p) => p.id === panel.active) ?? data.profiles[0];
      if (first) setProfileId(first.id);
    }
  }, [data, panel, profileId]);

  const entry = data?.profiles.find((p) => p.id === profileId);
  const profile = entry?.profile;
  const current = profile ? Math.min(layer, profile.layers.length - 1) : 0;

  /** Runs the save waiting for `what`, if any. A save that fails is kept, to run again with the
   * next flush, and the promise rejects. */
  const flush = useCallback((what: string): Promise<void> => {
    const save = pending.current.get(what);
    pending.current.delete(what);
    window.clearTimeout(timers.current.get(what));
    timers.current.delete(what);
    if (!save) return running.current.get(what) ?? Promise.resolve();
    const run = save().then(
      () => setError(null),
      (e) => {
        setError(String(e));
        if (!pending.current.has(what)) pending.current.set(what, save);
        throw e;
      },
    );
    running.current.set(what, run);
    const done = () => running.current.get(what) === run && running.current.delete(what);
    run.then(done, done);
    return run;
  }, []);

  /** Saves at once, or a little later while typing. */
  const schedule = useCallback(
    (what: string, save: () => Promise<void>, typing: boolean) => {
      pending.current.set(what, save);
      window.clearTimeout(timers.current.get(what));
      timers.current.set(
        what,
        window.setTimeout(() => flush(what).catch(() => {}), typing ? TYPING_MS : 0),
      );
    },
    [flush],
  );

  /** Saves what is still waiting, such as the last letters typed, and waits for saves running;
   * rejects if one fails. */
  const flushAll = useCallback(
    () => Promise.all([...new Set([...pending.current.keys(), ...running.current.keys()])].map(flush)),
    [flush],
  );

  /** Neuron wrote to a device or switched it: the devices are read again, and the profiles once the
   * edits still waiting are saved. */
  const loadDevicesAndModels = useCallback(() => {
    loadDevices();
    flushAll().then(loadData, () => {});
  }, [loadDevices, flushAll, loadData]);

  useEffect(() => {
    loadData();
    loadPanel();
    loadDevices();
    const unlisten = [
      listen("routing-changed", loadPanel),
      // Neuron switched a device's profile by itself.
      listen("devices-changed", loadDevicesAndModels),
      // Neuron read a device's buttons again, after a change on the device or by Neuron.
      listen<DeviceStatus[]>("device-read", ({ payload }) =>
        setDevices((devices) =>
          devices.map((device) => payload.find((read) => deviceId(read) === deviceId(device)) ?? device),
        ),
      ),
      // The files win over edits still waiting to be saved: "Recharger" means reading them.
      listen("profiles-reloaded", () => {
        timers.current.forEach((timer) => window.clearTimeout(timer));
        timers.current.clear();
        pending.current.clear();
        setGeneration((g) => g + 1);
        loadData();
      }),
      getCurrentWindow().onFocusChanged(({ payload: focused }) =>
        focused ? loadDevices() : flushAll().catch(() => {}),
      ),
    ];
    // ⌘Q quits once everything is saved.
    const quit = (e: KeyboardEvent) => {
      if (e.metaKey && e.key === "q") {
        e.preventDefault();
        // A save that fails keeps the window open, with the error.
        flushAll().then(
          () => api.quit(),
          () => {},
        );
      }
    };
    window.addEventListener("keydown", quit);
    return () => {
      unlisten.forEach((p) => p.then((stop) => stop()));
      window.removeEventListener("keydown", quit);
    };
  }, [loadData, loadPanel, loadDevices, loadDevicesAndModels, flushAll]);

  /** Shows `next` at once and saves it, a little later while typing. */
  const commit = useCallback(
    (id: string, next: Profile, typing = false) => {
      setData((d) => d && { ...d, profiles: d.profiles.map((p) => (p.id === id ? { id, profile: next } : p)) });
      schedule(`profile:${id}`, () => api.saveProfile(id, next), typing);
    },
    [schedule],
  );

  /** A module's new code, saved once typing pauses; saving loads the modules again. */
  const editScript = useCallback(
    (name: string, code: string) => {
      setData((d) => d && { ...d, scripts: d.scripts.map((s) => (s.name === name ? { name, code } : s)) });
      schedule(`script:${name}`, () => api.saveScript(name, code), true);
    },
    [schedule],
  );

  const commitShortcuts = useCallback(
    (next: Shortcut[], typing = false) => {
      setData((d) => d && { ...d, shortcuts: { shortcuts: next } });
      schedule("shortcuts", () => api.saveShortcuts(next), typing);
    },
    [schedule],
  );

  const connected = (device: string) => devices.find((d) => deviceId(d) === device);
  /** The connection `device` is reached by, which its model and drawing go by. */
  const connection = (device: string) => connectionOf(device, connected(device), data?.units);
  const modelOf = (device: string) =>
    (data?.models.find((m) => m.id === device) ?? data?.models.find((m) => m.id === connection(device)))?.model;
  /** The model of `device` as it is set: what its buttons send in the profile it uses. */
  const modelAsSetOf = (device: string) => modelAsSet(modelOf(device), connected(device));
  // Keep the physical ID for navigation. Persist only the emitted signal when known.
  const selectedSignal =
    selection && !awaitsSetup(selection.input, connected(selection.device))
      ? signalOf(selection.input, modelAsSetOf(selection.device))
      : undefined;
  const setAction = useCallback(
    (action: Action | null, typing = false) => {
      if (!entry || !selection) return;
      commit(
        entry.id,
        withAction(entry.profile, current, selection.device, selection.input, action, selectedSignal),
        typing,
      );
    },
    [entry, selection, current, commit, selectedSignal],
  );

  // Capture: the next key or combination typed becomes the action.
  useCapture(
    recording,
    (keys) => {
      setAction({ type: "keys", keys });
      setRecording(false);
    },
    () => setRecording(false),
  );

  // A capture only ever applies to what it was started on.
  useEffect(() => setRecording(false), [selection, current, profileId, section, renaming]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !picker && !recording) setSelection(null);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [picker, recording]);

  /** The layer of `device`, a keyboard, the profile editor draws, numbered from 1. */
  const keyboardLayer = (device: string) => {
    const status = connected(device);
    if (!status?.layerKeys.length) return undefined;
    return keyboardLayers[device] ?? (status.activeLayer ?? 0) + 1;
  };
  const drawingFor = (device: string) => drawingOf(connection(device), connected(device), keyboardLayer(device));
  // The devices the profile can be edited on, one at a time: those it binds an input of, the
  // connected ones first, then the other connected devices Neuron can draw.
  const bound = profile ? boundDevices(profile) : [];
  const drawn = devices.map(deviceId).filter((d) => drawingFor(d));
  const deskDevices = [...new Set([...bound.filter((d) => connected(d)), ...drawn, ...bound])];
  const shown: string | undefined = deskKey && deskDevices.includes(deskKey) ? deskKey : deskDevices[0];

  // The selection, a capture and the key list belong to the device shown: they go when another
  // device takes its place, as when it is unplugged.
  useEffect(() => {
    setSelection((s) => (s && s.device !== shown ? null : s));
    setRecording(false);
    setPicker(false);
  }, [shown]);
  // So do they when another layer of the keyboard is drawn, by the user or as the keyboard moved:
  // the key selected may not be on it.
  const shownLayer = shown ? keyboardLayer(shown) : undefined;
  useEffect(() => {
    setSelection(null);
    setRecording(false);
    setPicker(false);
  }, [shownLayer]);

  useFit(deskBox, desk, `${section}/${profileId}/${shown}/${data ? "ready" : ""}`);

  if (!data) {
    return <div className="win">{error && <p className="fatal">{error}</p>}</div>;
  }

  profileNames.clear();
  data.profiles.forEach(({ id, profile: p }) => profileNames.set(id, p.name || id));
  const deviceName = namesApart(
    [...devices.map(deviceId), ...Object.keys(data.units)],
    (device) =>
      data.deviceNames[device] ||
      (drawingFor(device)?.short ?? shortName(connected(device)?.name ?? modelOf(device)?.name ?? device)),
  );

  const editProfile = (id: string) => {
    setProfileId(id);
    setLayer(0);
    setSelection(null);
    setPicker(false);
    setRecording(false);
    setRenaming(null);
  };
  const createProfile = async () => {
    try {
      await flushAll();
      const id = await api.createProfile("Nouveau profil");
      setData(await api.editorState());
      editProfile(id);
      setRenaming("profile");
    } catch (e) {
      setError(String(e));
    }
  };
  const deleteProfile = (id: string) =>
    api.deleteProfile(id).then(
      () => {
        setProfileId(null);
        loadData();
      },
      (e) => setError(String(e)),
    );

  const createScript = async (name: string, code: string) => {
    try {
      await api.createScript(name, code);
      setError(null);
      setData((d) => d && { ...d, scripts: [...d.scripts, { name, code }].sort((a, b) => (a.name < b.name ? -1 : 1)) });
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    }
  };
  const deleteScript = (name: string) => {
    // A save still waiting would bring the file back.
    window.clearTimeout(timers.current.get(`script:${name}`));
    pending.current.delete(`script:${name}`);
    api.deleteScript(name).then(
      () => setData((d) => d && { ...d, scripts: d.scripts.filter((s) => s.name !== name) }),
      (e) => setError(String(e)),
    );
  };

  let main;
  if (section === "scripts") {
    main = (
      <ScriptsPanel
        generation={generation}
        paused={panel?.paused ?? false}
        moduleErrors={panel?.moduleErrors ?? {}}
        scripts={data.scripts}
        shortcuts={data.shortcuts?.shortcuts ?? []}
        scriptError={panel?.scriptError ?? null}
        saveError={error && `Impossible d’enregistrer : ${error}`}
        onEdit={editScript}
        onCreate={createScript}
        onDelete={deleteScript}
      />
    );
  } else if (section === "shortcuts") {
    // Devices to offer: those connected, and those a shortcut names.
    const named = (data.shortcuts?.shortcuts ?? []).flatMap((s) => s.devices ?? []);
    main = (
      <ShortcutsPanel
        shortcuts={data.shortcuts?.shortcuts ?? null}
        error={
          data.shortcutsError
            ? `shortcuts.json ne peut pas être lu : ${data.shortcutsError}. Corrige-le, puis recharge la configuration.`
            : error && `Impossible d’enregistrer : ${error}`
        }
        profiles={data.profiles}
        devices={[...new Set([...devices.map(deviceId), ...named])]}
        connected={devices}
        deviceName={deviceName}
        onChange={commitShortcuts}
      />
    );
  } else if (section === "devices") {
    const saved = () => {
      setError(null);
      loadData();
    };
    const failed = (e: unknown) => setError(String(e));
    const device = devices.find((d) => deviceId(d) === deviceKey) ?? devices[0];
    main = (
      <DevicePanel
        device={device}
        devices={devices}
        model={device && modelOf(deviceId(device))}
        onSelect={setDeviceKey}
        onChanged={loadDevicesAndModels}
        onRefresh={() => device && readDevice(device.id, setDevices)}
        switching={device && data?.switching[deviceId(device)]}
        onSwitching={(switching) => device && api.setDeviceSwitching(deviceId(device), switching).then(saved, failed)}
        onRename={(n, name) => device && api.setLayerName(deviceId(device), n, name).then(saved, failed)}
        names={data?.deviceNames ?? {}}
        onName={(id, name) => api.setDeviceName(id, name).then(saved, failed)}
        saveError={error}
        fresh={fresh}
      />
    );
  } else if (entry && profile && profile.layers.length > 0) {
    const L = profile.layers[current];
    const isActive = entry.id === panel?.active;
    const drawing = shown ? drawingFor(shown) : undefined;
    const drawnLayer = shownLayer;
    const keyboardLayerName = (n: number) => {
      const given = shown && givenName(data.layerNames, shown, n);
      return given ? `${n} · ${given}` : `Layer ${n}`;
    };
    // Inputs the profile binds that no drawing of the device has a cap for, such as a key no layer
    // of the keyboard sends any more: listed under it, so they can still be changed or removed. A
    // key another layer of the keyboard sends is found on that layer's drawing.
    const status = shown ? connected(shown) : undefined;
    const drawings = status?.layerKeys.length
      ? status.layerKeys.map((_, i) => drawingOf(connection(shown!), status, i + 1))
      : [drawing];
    const capped = new Set(drawings.flatMap((d) => d?.caps.map((c) => c.id) ?? []));
    if (shown) {
      const currentModel = modelAsSetOf(shown);
      for (const id of [...capped]) {
        const signal = signalOf(id, currentModel);
        if (signal && !awaitsSetup(id, status)) capped.add(signal);
      }
    }
    const loose = shown ? boundInputs(profile, shown).filter((input) => !capped.has(input)) : [];
    const update = (next: Profile, typing = false) => commit(entry.id, next, typing);
    const action = selection ? own(profile, current, selection.device, selection.input, selectedSignal) : undefined;
    const running = panel?.status === "active";
    const profileLead = (
      <span className="lead" style={{ background: tile(entry.id) }}>
        {monogram(profile.name)}
        {isActive && (
          <span
            className={`run ${running ? "" : "paused"}`}
            title={running ? "Profil en cours" : "Profil en cours · Neuron en pause"}
          />
        )}
      </span>
    );
    const layerLead = <span className="ldot" style={{ "--c": layerColor(current) } as CSSProperties} />;

    main = (
      <>
        <section className="stage" style={{ "--lc": layerColor(current) } as CSSProperties}>
          <header className="shead" data-tauri-drag-region>
            {renaming === "profile" ? (
              <Rename
                lead={profileLead}
                value={profile.name}
                onChange={(name) => update({ ...profile, name }, true)}
                onDone={() => setRenaming(null)}
              />
            ) : (
              <Switcher lead={profileLead} title={profile.name || "Sans nom"}>
                {(close) => (
                  <>
                    <div className="mh">Profils</div>
                    {data.profiles.map(({ id, profile: p }) => (
                      <button
                        key={id}
                        className={`opt ${id === entry.id ? "on" : ""}`}
                        onClick={() => {
                          editProfile(id);
                          close();
                        }}
                      >
                        <span className="mini" style={{ background: tile(id) }}>
                          {monogram(p.name)}
                        </span>
                        <span className="nm">{p.name || "Sans nom"}</span>
                        {id === panel?.active && <span className="tag">en cours</span>}
                        {id === entry.id && (
                          <span className="ck">
                            <Icon name="check" />
                          </span>
                        )}
                      </button>
                    ))}
                    <button
                      className="opt"
                      onClick={() => {
                        close();
                        createProfile();
                      }}
                    >
                      <span className="mini add">
                        <Icon name="plus" />
                      </span>
                      <span className="nm">Nouveau profil</span>
                    </button>
                    <div className="msep" />
                    {!isActive && (
                      <button
                        className="opt"
                        onClick={() => {
                          close();
                          api.selectProfile(entry.id);
                        }}
                      >
                        <span className="nm">Utiliser « {profile.name} »</span>
                      </button>
                    )}
                    <button
                      className="opt"
                      onClick={() => {
                        close();
                        setRenaming("profile");
                      }}
                    >
                      <span className="nm">Renommer « {profile.name} »</span>
                    </button>
                    <ConfirmItem
                      label={`Supprimer « ${profile.name} »`}
                      confirm="Cliquer encore pour supprimer"
                      disabled={data.profiles.length > 1 ? undefined : "Le dernier profil ne peut pas être supprimé."}
                      onConfirm={() => {
                        close();
                        deleteProfile(entry.id);
                      }}
                    />
                  </>
                )}
              </Switcher>
            )}
            {renaming === "layer" ? (
              <Rename
                lead={layerLead}
                value={L.name}
                onChange={(name) =>
                  update(
                    { ...profile, layers: profile.layers.map((l, i) => (i === current ? { ...l, name } : l)) },
                    true,
                  )
                }
                onDone={() => setRenaming(null)}
              />
            ) : (
              <Switcher lead={layerLead} title={L.name || "Sans nom"}>
                {(close) => (
                  <>
                    <div className="mh">Layers</div>
                    {profile.layers.map((l, i) => (
                      <button
                        key={l.id}
                        className={`opt ${i === current ? "on" : ""}`}
                        onClick={() => {
                          setLayer(i);
                          setRecording(false);
                          close();
                        }}
                      >
                        <span className="mdot" style={{ background: layerColor(i) }} />
                        <span className="nm">{l.name || "Sans nom"}</span>
                        {i === current && (
                          <span className="ck">
                            <Icon name="check" />
                          </span>
                        )}
                      </button>
                    ))}
                    <button
                      className="opt"
                      onClick={() => {
                        const n = profile.layers.length;
                        update({
                          ...profile,
                          layers: [...profile.layers, { id: newLayerId(profile), name: `Layer ${n + 1}` }],
                        });
                        setLayer(n);
                        setSelection(null);
                        close();
                        setRenaming("layer");
                      }}
                    >
                      <span className="mini add">
                        <Icon name="plus" />
                      </span>
                      <span className="nm">Nouveau layer</span>
                    </button>
                    <div className="msep" />
                    <button
                      className="opt"
                      onClick={() => {
                        close();
                        setRenaming("layer");
                      }}
                    >
                      <span className="nm">Renommer « {L.name} »</span>
                    </button>
                    <ConfirmItem
                      label={`Supprimer « ${L.name} »`}
                      confirm="Cliquer encore pour supprimer"
                      disabled={current > 0 ? undefined : "Le layer de base ne peut pas être supprimé."}
                      onConfirm={() => {
                        close();
                        update(withoutLayer(profile, current));
                        setLayer(current - 1);
                      }}
                    />
                  </>
                )}
              </Switcher>
            )}
            {shown && (
              <Switcher
                lead={
                  <span className="lead dev">
                    <Icon name={deviceIcon(connected(shown))} />
                  </span>
                }
                title={deviceName(shown)}
              >
                {(close) => (
                  <>
                    <div className="mh">Appareils</div>
                    {deskDevices.map((d) => (
                      <button
                        key={d}
                        className={`opt ${d === shown ? "on" : ""}`}
                        onClick={() => {
                          setDeskKey(d);
                          setSelection(null);
                          close();
                        }}
                      >
                        <span className="mini dev">
                          <Icon name={deviceIcon(connected(d))} />
                        </span>
                        <span className="nm">{deviceName(d)}</span>
                        {!connected(d) && <span className="tag">non connecté</span>}
                        {d === shown && (
                          <span className="ck">
                            <Icon name="check" />
                          </span>
                        )}
                      </button>
                    ))}
                  </>
                )}
              </Switcher>
            )}
            {shown && drawnLayer && (
              // The keys the keyboard sends on one of its layers, which the profile binds: numbered as
              // the keyboard's layers are elsewhere, apart from the profile's own.
              <Switcher
                lead={<span className="ldot" style={{ "--c": layerColor(drawnLayer - 1) } as CSSProperties} />}
                title={keyboardLayerName(drawnLayer)}
              >
                {(close) => (
                  <>
                    <div className="mh">Layers du clavier</div>
                    {connected(shown)?.layerKeys.map((_, i) => (
                      <button
                        key={i}
                        className={`opt ${i + 1 === drawnLayer ? "on" : ""}`}
                        onClick={() => {
                          setKeyboardLayers((all) => ({ ...all, [shown]: i + 1 }));
                          close();
                        }}
                      >
                        <span className="mdot" style={{ background: layerColor(i) }} />
                        <span className="nm">{keyboardLayerName(i + 1)}</span>
                        {i === connected(shown)?.activeLayer && <span className="tag">actif</span>}
                        {i + 1 === drawnLayer && (
                          <span className="ck">
                            <Icon name="check" />
                          </span>
                        )}
                      </button>
                    ))}
                  </>
                )}
              </Switcher>
            )}
          </header>
          {error && <p className="save-error">Impossible d’enregistrer : {error}</p>}
          <div className="deskwrap" ref={deskBox}>
            <div className="desk" ref={desk}>
              {!shown ? (
                <p className="empty">Branche un appareil Razer ou Dygma pour le configurer.</p>
              ) : drawing ? (
                <div className="dev">
                  <Board
                    device={shown}
                    drawing={drawing}
                    profile={profile}
                    layer={current}
                    signals={(input) =>
                      awaitsSetup(input, connected(shown)) ? undefined : signalOf(input, modelAsSetOf(shown))
                    }
                    selection={selection}
                    onSelect={(s) => {
                      setSelection(s);
                      setRecording(false);
                    }}
                  />
                  {!connected(shown) && (
                    <div className="devlab">
                      <span>non connecté</span>
                    </div>
                  )}
                  {loose.length > 0 && (
                    <InputList
                      device={shown}
                      inputs={loose}
                      name=""
                      note={
                        drawnLayer
                          ? "Liées dans ce profil, mais sur aucun layer du dessin"
                          : "Liées dans ce profil, mais absentes du dessin"
                      }
                      model={modelAsSetOf(shown)}
                      profile={profile}
                      layer={current}
                      selection={selection}
                      onSelect={(s) => {
                        setSelection(s);
                        setRecording(false);
                      }}
                    />
                  )}
                </div>
              ) : (
                <InputList
                  device={shown}
                  inputs={loose}
                  name={deviceName(shown)}
                  note={
                    connected(shown)?.error
                      ? "Appareil indisponible · entrées du profil"
                      : connected(shown)
                        ? "Dessin à venir · entrées du profil"
                        : "Non connecté · entrées du profil"
                  }
                  model={modelAsSetOf(shown)}
                  profile={profile}
                  layer={current}
                  selection={selection}
                  onSelect={(s) => {
                    setSelection(s);
                    setRecording(false);
                  }}
                />
              )}
            </div>
          </div>
          <Legend color={layerColor(current)} />
        </section>
        <aside className="insp">
          {selection ? (
            <InputInspector
              key={`${selection.device}/${selection.input}/${current}`}
              profile={profile}
              layer={current}
              selection={selection}
              model={modelAsSetOf(selection.device)}
              setup={(() => {
                const { device, input } = selection;
                const status = connected(device);
                const note = setupNote(input, status, modelOf(device), drawingFor(device));
                // Not on what Neuron read last of a device named by its connection: nothing could
                // tell another one of its model in its place.
                if (!note || (!fresh && status && namedByConnection(status))) return undefined;
                // Written or refused (the device changed since), the devices are read again before
                // the note can be clicked again.
                const reveal = async () => {
                  if (!note.seen) return;
                  const [profile, action] = note.seen;
                  await api
                    .revealInput(device, input, profile, action)
                    .finally(() => api.devices().then(setDevices, () => {}));
                };
                return { ...note, reveal };
              })()}
              drawing={drawingFor(selection.device)}
              deviceName={deviceName(selection.device)}
              devices={devices}
              nameOf={deviceName}
              profiles={data.profiles.map(({ id, profile: p }) => [id, p.name || id])}
              recording={recording}
              onChange={setAction}
              onPick={() => {
                setRecording(false);
                setPicker(true);
              }}
              onRecord={setRecording}
            />
          ) : (
            <LayerSummary name={L.name} />
          )}
        </aside>
        {picker && selection && (
          <KeyPicker
            action={action}
            color={layerColor(current)}
            subtitle={`${deviceName(selection.device)} · ${inputLabel(selection.input, modelOf(selection.device), drawingFor(selection.device))} · ${L.name}`}
            onPick={(key) => {
              setAction(pickKey(action, key));
              setPicker(false);
            }}
            onToggleModifier={(key) => {
              const next = toggleModifier(action, key);
              if (next) setAction(next);
            }}
            onClose={() => setPicker(false)}
          />
        )}
      </>
    );
  } else if (entry && profile) {
    // Written by hand without layers: offer the base layer every profile needs.
    main = (
      <section className="stage blank">
        <p>« {profile.name} » n’a aucun layer.</p>
        <button
          className="act-btn"
          onClick={() => commit(entry.id, { ...profile, layers: [{ id: "base", name: "Base" }] })}
        >
          Ajouter le layer de base
        </button>
      </section>
    );
  } else if (data.profiles.length === 0) {
    main = (
      <section className="stage blank">
        <p>Aucun profil lisible dans le dossier de configuration.</p>
        <button className="act-btn" onClick={createProfile}>
          Nouveau profil
        </button>
      </section>
    );
  }

  return (
    <div className="win">
      <svg width="0" height="0" style={{ position: "absolute" }} aria-hidden="true">
        <defs>
          <linearGradient id="gBody" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="0" y2="360">
            <stop offset="0" stopColor="#1f2024" />
            <stop offset="1" stopColor="#17181b" />
          </linearGradient>
          <radialGradient id="gSheen" cx=".3" cy=".18" r=".7">
            <stop offset="0" stopColor="#fff" stopOpacity=".045" />
            <stop offset="1" stopColor="#fff" stopOpacity="0" />
          </radialGradient>
          <filter id="fShadow" x="-30%" y="-30%" width="160%" height="170%">
            <feDropShadow dx="0" dy="12" stdDeviation="14" floodColor="#000" floodOpacity=".45" />
          </filter>
        </defs>
      </svg>
      <Rail
        section={section}
        panel={panel}
        devices={devices}
        onSection={(next) => {
          setSection(next);
          setPicker(false);
          setRecording(false);
        }}
      />
      <LayerNames.Provider value={data.layerNames}>
        <UnitConnections.Provider value={data.units}>{main}</UnitConnections.Provider>
      </LayerNames.Provider>
    </div>
  );
}
