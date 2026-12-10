import { useContext, useEffect, useState } from "react";
import { Icon, type IconName } from "../icons";
import { layerColor } from "../shared";
import { useCapture } from "./capture";
import { DeviceChoice, newDeviceAction, unheld } from "./DeviceCommands";
import { buttonName, commandName, scrollName } from "./drawings";
import { ActionDetail, MODES, ProfileChoice, pickKey, toggleModifier } from "./Inspector";
import { KeyPicker } from "./KeyPicker";
import { LayerNames, givenName } from "./layerNames";
import { MEDIA, MediaIcon, keyLabel } from "./keys";
import type { DeviceStatus, LayerMode } from "../api";
import { profileNames, type Action, type Profile } from "./profile";
import { comboAction, comboCaps, comboOf, tidy, type Shortcut } from "./shortcuts";

/** The tiles of inputs, without inheritance: a shortcut sits on no layer. */
type Tile = "keys" | "button" | "text" | "script" | "layer" | "profile" | "device" | "disabled";

const TILES: [Tile, IconName, string][] = [
  ["keys", "keys", "Touches"],
  ["button", "mouse", "Souris"],
  ["text", "text", "Texte"],
  ["script", "script", "Script"],
  ["layer", "layers", "Layer"],
  ["profile", "sliders", "Profil"],
  ["device", "devices", "Appareil"],
  ["disabled", "off", "Rien"],
];

const ICONS: Record<Action["type"], IconName> = {
  keys: "keys",
  media: "keys",
  button: "mouse",
  scroll: "mouse",
  text: "text",
  script: "script",
  layer: "layers",
  profile: "sliders",
  device: "devices",
  disabled: "off",
};

/** Triggers: value, button, how the combination well says it, hint under the key. */
const TRIGGERS: [NonNullable<Shortcut["on"]>, string, string, string][] = [
  ["press", "Appui", "à l’appui", "Exactement ces modificateurs : ⌥E et ⌥⇧E sont deux raccourcis."],
  [
    "release",
    "Relâchement",
    "au relâchement",
    "Se déclenche à chaque relâchement de la touche, quoi qu’on tienne d’autre. La touche passe quand même.",
  ],
  [
    "double",
    "Double appui",
    "en double appui",
    "Deux appuis rapprochés sur la touche seule, comme ⇧⇧ ou ⌘⌘. Se déclenche au deuxième relâchement ; la touche passe quand même.",
  ],
];

/** A new shortcut: F13, doing nothing until it is set. */
const NEW: Shortcut = { key: "f13", action: { type: "disabled" } };

/** The layers a shortcut can engage: those of the profiles it applies to, by id, in order. */
function layersOf(profiles: Profile[]): [string, string][] {
  const seen = new Map<string, string>();
  profiles.forEach((p) => p.layers.forEach((l) => !seen.has(l.id) && seen.set(l.id, l.name || l.id)));
  return [...seen];
}

/** What an action does, in a row of the list. */
function ActionSummary({
  action,
  layers,
  deviceName,
}: {
  action: Action;
  layers: [string, string][];
  deviceName: (id: string) => string;
}) {
  const names = useContext(LayerNames);
  switch (action.type) {
    case "keys":
      return (
        <span className="kb">
          {action.keys.map((k) => (
            <kbd key={k}>{keyLabel(k)}</kbd>
          ))}
        </span>
      );
    case "media":
      return (
        <span className="kb">
          <kbd>
            <MediaIcon media={action.media} />
          </kbd>
          {MEDIA[action.media]?.[0]}
        </span>
      );
    case "button":
      return <span>{buttonName(action.button)}</span>;
    case "scroll":
      return <span>{scrollName(action.direction)}</span>;
    case "device":
      return (
        <span>
          {deviceName(action.device)} ·{" "}
          {commandName(action.command, (n) => givenName(names, action.device, n) ?? `Layer ${n}`)}
        </span>
      );
    case "text":
      return <span className="txt">{action.text ? `« ${action.text} »` : "Texte vide"}</span>;
    case "script":
      return <code>{action.code || "Script vide"}</code>;
    case "layer":
      return (
        <span>
          {MODES[action.mode][0]} {layers.find(([id]) => id === action.layer)?.[1] ?? action.layer}
        </span>
      );
    case "profile":
      return <span>Profil « {profileNames.get(action.profile) ?? action.profile} »</span>;
    case "disabled":
      return <span className="dim">Rien</span>;
  }
}

/** Picks the layer and mode of a layer action. */
function LayerChoice({
  layers,
  hold,
  action,
  onChange,
}: {
  layers: [string, string][];
  /** Offer "Maintenir": only a press can hold a layer, a release or a double tap lets go at once. */
  hold: boolean;
  action: Extract<Action, { type: "layer" }>;
  onChange: (action: Action) => void;
}) {
  return (
    <>
      <div className="lchips">
        {layers.map(([id, name], i) => (
          <button
            key={id}
            className={`lch ${action.layer === id ? "on" : ""}`}
            style={{ "--c": layerColor(i) } as React.CSSProperties}
            onClick={() => onChange({ ...action, layer: id })}
          >
            <i />
            {name}
          </button>
        ))}
      </div>
      <div className="seg">
        {(Object.keys(MODES) as LayerMode[])
          .filter((m) => hold || m !== "hold")
          .map((m) => (
            <button key={m} className={action.mode === m ? "on" : ""} onClick={() => onChange({ ...action, mode: m })}>
              {MODES[m][0]}
            </button>
          ))}
      </div>
      <p className="hint">
        {MODES[action.mode][1]} Le layer de ce nom dans le profil en service ; sans lui, le raccourci ne fait rien.
      </p>
    </>
  );
}

/** Two clicks to delete: the first one asks. */
function DeleteButton({ onDelete }: { onDelete: () => void }) {
  const [asking, setAsking] = useState(false);
  return (
    <button
      className={`delbtn ${asking ? "ask" : ""}`}
      onBlur={() => setAsking(false)}
      onClick={() => (asking ? onDelete() : setAsking(true))}
    >
      {asking ? "Cliquer encore pour supprimer" : "Supprimer ce raccourci"}
    </button>
  );
}

/** Where a shortcut applies: every profile or device, or those of a list. */
function Scope({
  title,
  all,
  items,
  chosen,
  onChange,
}: {
  title: string;
  all: string;
  items: [string, string][];
  chosen: string[] | undefined;
  onChange: (chosen: string[] | undefined) => void;
}) {
  return (
    <>
      <div className="sh">{title}</div>
      <label className="swrow">
        <span>{all}</span>
        <button
          className={`sw ${chosen ? "" : "on"}`}
          role="switch"
          aria-checked={!chosen}
          onClick={() => onChange(chosen ? undefined : [])}
        />
      </label>
      {chosen && (
        <div className="checks">
          {items.map(([id, name]) => (
            <label key={id} className="check">
              <input
                type="checkbox"
                checked={chosen.includes(id)}
                onChange={(e) => onChange(e.target.checked ? [...chosen, id] : chosen.filter((c) => c !== id))}
              />
              {name}
            </label>
          ))}
          {items.length === 0 && <p className="hint flush">Aucun pour l’instant.</p>}
        </div>
      )}
    </>
  );
}

/** The shortcut list and, for the one selected, its combination, trigger, action and scope. */
export function ShortcutsPanel({
  shortcuts,
  error,
  profiles,
  devices,
  connected,
  deviceName,
  onChange,
}: {
  /** `null` when `shortcuts.json` could not be read. */
  shortcuts: Shortcut[] | null;
  error: string | null;
  /** Every profile, by id. */
  profiles: { id: string; profile: Profile }[];
  /** Ids of the devices to offer: connected, or named by a shortcut. */
  devices: string[];
  /** The connected devices, for `device` actions. */
  connected: DeviceStatus[];
  deviceName: (id: string) => string;
  /** `typing` saves a little later. */
  onChange: (shortcuts: Shortcut[], typing?: boolean) => void;
}) {
  const [index, setIndex] = useState<number | null>(null);
  const [picker, setPicker] = useState<"combo" | "action" | null>(null);
  const [recording, setRecording] = useState<"combo" | "action" | null>(null);
  const list = shortcuts ?? [];
  const selected = index !== null ? list[index] : undefined;
  const names: [string, string][] = profiles.map(({ id, profile: p }) => [id, p.name || id]);
  // A layer action engages the layer of that id in the profile in use: those of the profiles the
  // shortcut applies to are the ones to offer and to name it by.
  const layersFor = (s: Shortcut | undefined) =>
    layersOf(profiles.filter(({ id }) => !s?.profiles || s.profiles.includes(id)).map((p) => p.profile));
  const layers = layersFor(selected);

  // A shortcut just added sits at the end of the list: bring it into view.
  useEffect(() => document.querySelector(".scrow.on")?.scrollIntoView({ block: "nearest" }), [index]);

  /** Selects another shortcut: a capture or the key list only applies to the one it was opened on. */
  const select = (i: number | null) => {
    setIndex(i);
    setRecording(null);
    setPicker(null);
  };

  const update = (next: Shortcut, typing = false) => {
    if (index === null) return;
    onChange(
      list.map((s, i) => (i === index ? tidy(next) : s)),
      typing,
    );
  };
  const setCombo = (keys: string[]) => {
    const combo = comboOf(keys);
    if (selected && combo) update({ ...selected, ...combo });
  };
  const setAction = (action: Action, typing = false) => selected && update({ ...selected, action }, typing);

  useCapture(
    recording === "combo",
    (keys) => {
      setCombo(keys);
      setRecording(null);
    },
    () => setRecording(null),
  );
  useCapture(
    recording === "action",
    (keys) => {
      setAction({ type: "keys", keys });
      setRecording(null);
    },
    () => setRecording(null),
  );

  const add = () => {
    onChange([...list, NEW]);
    setIndex(list.length);
    setRecording("combo");
  };

  const scope = (s: Shortcut) =>
    [
      ...(s.profiles
        ? [s.profiles.map((id) => names.find(([p]) => p === id)?.[1] ?? id).join(", ") || "aucun profil"]
        : []),
      ...(s.devices ? [s.devices.map(deviceName).join(", ") || "aucun appareil"] : []),
    ].join(" · ");

  const on = selected?.on ?? "press";
  // Release and double-tap shortcuts take no modifiers.
  const bare = on !== "press";
  const type = selected?.action.type;
  const tile: Tile | null = !type ? null : type === "media" ? "keys" : type === "scroll" ? "button" : type;
  // Nothing to command without a device that takes commands.
  const firstDevice = newDeviceAction(undefined, connected, on === "press");
  const setTile = (t: Tile) => {
    if (t === tile) return;
    setRecording(null);
    if (t === "keys") {
      setAction({ type: "keys", keys: ["f13"] });
      setPicker("action");
    } else if (t === "button") setAction({ type: "button", button: 3 });
    else if (t === "text") setAction({ type: "text", text: "" });
    else if (t === "script") setAction({ type: "script", code: "" });
    else if (t === "layer") {
      const target = layers[1] ?? layers[0];
      if (target) setAction({ type: "layer", mode: on === "press" ? "hold" : "toggle", layer: target[0] });
    } else if (t === "profile" && names[0]) setAction({ type: "profile", profile: names[0][0] });
    else if (t === "device" && firstDevice) setAction(firstDevice);
    else if (t === "disabled") setAction({ type: "disabled" });
  };

  return (
    <>
      <section className="stage sc">
        <header className="shead" data-tauri-drag-region>
          <h1 className="stitle">Raccourcis</h1>
          {shortcuts && (
            <button className="newbtn" onClick={add}>
              <Icon name="plus" />
              Nouveau
            </button>
          )}
        </header>
        {error && <p className="save-error">{error}</p>}
        <div className="sclist">
          {list.map((s, i) => (
            <button key={i} className={`scrow ${i === index ? "on" : ""}`} onClick={() => select(i)}>
              <span className="combo">
                {comboCaps(s).map((c, j) => (
                  <kbd key={j}>{c}</kbd>
                ))}
                {s.on === "release" && <span className="rel">relâché</span>}
              </span>
              <span className="act">
                <Icon name={ICONS[s.action.type]} />
                <ActionSummary
                  action={s.action}
                  layers={s.action.type === "layer" ? layersFor(s) : []}
                  deviceName={deviceName}
                />
              </span>
              <span className="scope">{scope(s)}</span>
            </button>
          ))}
          {shortcuts && list.length === 0 && (
            <p className="empty">Aucun raccourci. « Nouveau » en ajoute un, à enregistrer au clavier.</p>
          )}
        </div>
        <div className="try">
          <input placeholder="Essaie tes raccourcis ici…" spellCheck={false} autoComplete="off" />
        </div>
      </section>
      <aside className="insp">
        {selected ? (
          <div className={recording ? "recording" : ""}>
            <div className="ey">Raccourci</div>
            <div className="well combo-well">
              <span className="combo big">
                {recording === "combo" ? (
                  <span className="listen">Appuie sur la combinaison…</span>
                ) : (
                  comboCaps(selected).map((c, j) => <kbd key={j}>{c}</kbd>)
                )}
              </span>
              <small>{TRIGGERS.find(([t]) => t === on)?.[2]}</small>
            </div>
            <ActionDetail
              action={comboAction(selected)}
              recording={recording === "combo"}
              modifiers={!bare}
              hint={TRIGGERS.find(([t]) => t === on)?.[3]}
              onChange={(a) => a.type === "keys" && setCombo(a.keys)}
              onPick={() => setPicker("combo")}
              onRecord={(on) => setRecording(on ? "combo" : null)}
            />
            <div className="sh">Déclenchement</div>
            <div className="seg">
              {TRIGGERS.map(([t, name]) => (
                <button
                  key={t}
                  className={on === t ? "on" : ""}
                  onClick={() =>
                    update({
                      ...selected,
                      on: t,
                      // A layer or a DPI held by a release or a double tap would be let go at once.
                      ...(t !== "press" && selected.action.type === "layer" && selected.action.mode === "hold"
                        ? { action: { ...selected.action, mode: "toggle" as LayerMode } }
                        : t !== "press"
                          ? { action: unheld(selected.action) }
                          : {}),
                    })
                  }
                >
                  {name}
                </button>
              ))}
            </div>
            <div className="sh">Action</div>
            <div className="tiles">
              {TILES.map(([t, icon, name]) => (
                <button
                  key={t}
                  className={`tl ${tile === t ? "on" : ""}`}
                  // Nothing to engage, to switch to or to command.
                  disabled={
                    (t === "layer" && !layers.length) ||
                    (t === "profile" && !names.length) ||
                    (t === "device" && tile !== "device" && !firstDevice)
                  }
                  onClick={() => setTile(t)}
                >
                  <Icon name={icon} />
                  {name}
                </button>
              ))}
            </div>
            <div className="dtl">
              {selected.action.type === "disabled" ? (
                <p className="hint flush">La combinaison ne fait rien : l’app ne la reçoit pas.</p>
              ) : selected.action.type === "layer" ? (
                <LayerChoice layers={layers} hold={on === "press"} action={selected.action} onChange={setAction} />
              ) : selected.action.type === "profile" ? (
                <ProfileChoice profiles={names} action={selected.action} onChange={setAction} />
              ) : selected.action.type === "device" ? (
                <DeviceChoice
                  action={selected.action}
                  devices={connected}
                  held={!bare}
                  deviceName={deviceName}
                  onChange={setAction}
                />
              ) : (
                <ActionDetail
                  action={selected.action}
                  recording={recording === "action"}
                  onChange={setAction}
                  onPick={() => setPicker("action")}
                  onRecord={(on) => setRecording(on ? "action" : null)}
                />
              )}
            </div>
            <Scope
              title="Profils"
              all="Tous les profils"
              items={names}
              chosen={selected.profiles}
              onChange={(chosen) => update({ ...selected, profiles: chosen })}
            />
            <Scope
              title="Appareils"
              all="Tous les appareils"
              items={[...new Set([...devices, ...(selected.devices ?? [])])].map((d) => [d, deviceName(d)])}
              chosen={selected.devices}
              onChange={(chosen) => update({ ...selected, devices: chosen })}
            />
            <DeleteButton
              onDelete={() => {
                onChange(list.filter((_, i) => i !== index));
                select(null);
              }}
            />
          </div>
        ) : (
          <div className="idle">
            <Icon name="keys" />
            <p>Clique un raccourci pour le modifier.</p>
          </div>
        )}
      </aside>
      {picker && selected && (
        <KeyPicker
          action={picker === "combo" ? comboAction(selected) : selected.action}
          color="#8a9bff"
          keysOnly={picker === "combo"}
          subtitle={picker === "combo" ? "Combinaison du raccourci" : "Action du raccourci"}
          onPick={(key) => {
            // The key picked replaces the shortcut's key; its modifiers stay, unless it takes none.
            if (picker === "combo") update({ ...selected, key, modifiers: bare ? [] : selected.modifiers });
            else setAction(pickKey(selected.action, key));
            setPicker(null);
          }}
          onToggleModifier={(key) => {
            if (picker === "combo") {
              const next = toggleModifier(comboAction(selected), key);
              if (next?.type === "keys") setCombo(next.keys);
            } else {
              const next = toggleModifier(selected.action, key);
              if (next) setAction(next);
            }
          }}
          onClose={() => setPicker(null)}
        />
      )}
    </>
  );
}
