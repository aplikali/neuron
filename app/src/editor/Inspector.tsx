import { useState } from "react";
import type { DeviceStatus, LayerMode } from "../api";
import { Icon, type IconName } from "../icons";
import { layerColor } from "../shared";
import { actionLabel, capState, type Selection } from "./Board";
import { DeviceChoice, newDeviceAction } from "./DeviceCommands";
import {
  SCROLLS,
  buttonName,
  inputLabel,
  signalLabel,
  signalOf,
  signalRole,
  unsupported,
  type Drawing,
} from "./drawings";
import { Modifiers } from "./KeyPicker";
import { MEDIA, MediaIcon, keyLabel, keyName, mainKey, sortKeys } from "./keys";
import { own, resolve, type Action, type ActionType, type DeviceModel, type Profile } from "./profile";

export const MODES: Record<LayerMode, [string, string]> = {
  hold: ["Maintenir", "Actif tant que l’entrée est maintenue."],
  toggle: ["Basculer", "Chaque appui active ou désactive le layer."],
  move_to: ["Aller à", "Désactive tous les layers, puis active celui-ci."],
  one_shot: ["Une fois", "Actif pour le prochain appui seulement."],
};

/** The tile an action belongs to; media keys are picked with the other keys, and scrolling with the
 * mouse buttons. */
type Tile = Exclude<ActionType, "media" | "scroll"> | "inherit";

const TILES: [Tile, IconName, string][] = [
  ["keys", "keys", "Touches"],
  ["button", "mouse", "Souris"],
  ["text", "text", "Texte"],
  ["script", "script", "Script"],
  ["layer", "layers", "Layer"],
  ["profile", "sliders", "Profil"],
  ["device", "devices", "Appareil"],
  ["disabled", "off", "Rien"],
  ["inherit", "inherit", "Hériter"],
];

/** Picks the profile a `profile` action puts in use. */
export function ProfileChoice({
  profiles,
  action,
  onChange,
}: {
  profiles: [string, string][];
  action: Extract<Action, { type: "profile" }>;
  onChange: (action: Action) => void;
}) {
  return (
    <>
      <div className="lchips">
        {profiles.map(([id, name]) => (
          <button
            key={id}
            className={`lch ${action.profile === id ? "on" : ""}`}
            style={{ "--c": "var(--acc)" } as React.CSSProperties}
            onClick={() => onChange({ type: "profile", profile: id })}
          >
            {name}
          </button>
        ))}
      </div>
      <p className="hint">Met ce profil en service, comme le choisir dans la barre de menus.</p>
    </>
  );
}

/** Modifier pressed alone with the others, or toggled in a combination. */
export function toggleModifier(action: Action | undefined, key: string): Action | null {
  if (action?.type !== "keys") return null;
  const keys = action.keys.includes(key) ? action.keys.filter((k) => k !== key) : sortKeys([...action.keys, key]);
  return keys.length ? { type: "keys", keys } : null;
}

/** The action for `key` picked in the list, keeping the modifiers of `action`. */
export function pickKey(action: Action | undefined, key: string): Action {
  if (MEDIA[key]) return { type: "media", media: key };
  const kept = action?.type === "keys" ? action.keys.filter((k) => k !== mainKey(action.keys)) : [];
  return { type: "keys", keys: sortKeys([...kept, key]) };
}

/** Edits what the selected input does on the layer being edited. */
/** Why Neuron does not see an input the device handles itself, and the click that makes the
 * device's profile in use send the input's key instead. */
function SetupNote({ note, sends, reveal }: { note: string; sends?: string; reveal: () => Promise<void> }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = () => {
    setBusy(true);
    setError(null);
    reveal()
      .catch((e) => setError(String(e)))
      .finally(() => setBusy(false));
  };
  return (
    <div className="note warn setupnote">
      <p>{note}</p>
      {sends && (
        <>
          <button className="act-btn" disabled={busy} onClick={run}>
            {busy ? "Écriture…" : "Faire voir ce bouton à Neuron"}
          </button>
          <p className="hint">Il enverra {sends} dans ce profil de l’appareil, à la place.</p>
        </>
      )}
      {error && <p className="hint warn">Impossible d’écrire dans l’appareil : {error}</p>}
    </div>
  );
}

export function InputInspector({
  profile,
  layer,
  selection,
  model,
  setup,
  drawing,
  deviceName,
  devices,
  nameOf,
  profiles,
  recording,
  onChange,
  onPick,
  onRecord,
}: {
  profile: Profile;
  /** Every profile, by id and name, for `profile` actions. */
  profiles: [string, string][];
  layer: number;
  selection: Selection;
  model: DeviceModel | undefined;
  /** Why Neuron does not see this input in the profile the device uses (see `onboard.ts`), and the
   * click that writes the key it sends instead: on the user's click only. */
  setup?: { note: string; sends?: string; reveal: () => Promise<void> };
  drawing: Drawing | undefined;
  deviceName: string;
  /** The connected devices, for `device` actions. */
  devices: DeviceStatus[];
  /** The name of any device. */
  nameOf: (device: string) => string;
  recording: boolean;
  /** A new action, or `null` to inherit; `typing` saves a little later. */
  onChange: (action: Action | null, typing?: boolean) => void;
  onPick: () => void;
  onRecord: (on: boolean) => void;
}) {
  const { device, input } = selection;
  const L = profile.layers[layer];
  const signal = signalOf(input, model);
  const label = inputLabel(input, model, drawing);
  // Keys that send the same thing are one input, on a keyboard set up that way (the Defy).
  const shared = drawing?.caps.filter((c) => c.id === input).length ?? 0;
  // A wheel notch is pressed and released at once: nothing to hold.
  const notch = signal?.startsWith("wheel:") ?? false;
  const head = (
    <>
      <div className="ey">{deviceName}</div>
      <div className="ih">{label}</div>
    </>
  );
  const reason = unsupported(signal);
  if (reason) {
    return (
      <>
        {head}
        <div className="note">{reason}</div>
      </>
    );
  }

  const action = own(profile, layer, device, input, signal);
  const state = capState(profile, device, input, signal, layer, false);
  const below = layer > 0 ? resolve(profile, device, input, layer - 1, signal) : null;
  const tile: Tile = !action
    ? "inherit"
    : action.type === "media"
      ? "keys"
      : action.type === "scroll"
        ? "button"
        : action.type;
  // Nothing to command without a device that takes commands.
  const firstDevice = newDeviceAction(device, devices, !notch);

  const setTile = (t: Tile) => {
    if (t === tile) return;
    onRecord(false);
    if (t === "inherit") return onChange(null);
    if (t === "keys") {
      const native = signal?.startsWith("key:") ? signal.slice(4) : null;
      onChange({ type: "keys", keys: [native ?? "f13"] });
      if (!native) onPick();
    } else if (t === "button") onChange({ type: "button", button: 3 });
    else if (t === "text") onChange({ type: "text", text: "" });
    else if (t === "script") onChange({ type: "script", code: "" });
    else if (t === "profile" && profiles[0]) onChange({ type: "profile", profile: profiles[0][0] });
    else if (t === "device" && firstDevice) onChange(firstDevice);
    else if (t === "disabled") onChange({ type: "disabled" });
    else if (t === "layer") {
      const target = profile.layers.find((_, i) => i > 0 && i !== layer) ?? profile.layers[0];
      onChange({ type: "layer", layer: target.id, mode: notch ? "toggle" : "hold" });
    }
  };

  let detail;
  if (action && ["keys", "media", "button", "scroll", "text", "script"].includes(action.type)) {
    detail = (
      <ActionDetail action={action} recording={recording} onChange={onChange} onPick={onPick} onRecord={onRecord} />
    );
  } else if (action?.type === "device") {
    detail = <DeviceChoice action={action} devices={devices} held={!notch} deviceName={nameOf} onChange={onChange} />;
  } else if (action?.type === "layer") {
    // "Maintenir" only shows on a notch that has it already, from a profile written by hand.
    const modes = (Object.keys(MODES) as LayerMode[]).filter((m) => !notch || m !== "hold" || action.mode === "hold");
    detail = (
      <>
        <div className="lchips">
          {profile.layers.map((l, i) => (
            <button
              key={l.id}
              className={`lch ${action.layer === l.id ? "on" : ""}`}
              style={{ "--c": layerColor(i) } as React.CSSProperties}
              onClick={() => onChange({ ...action, layer: l.id })}
            >
              <i />
              {l.name}
            </button>
          ))}
        </div>
        <div className="seg">
          {modes.map((m) => (
            <button key={m} className={action.mode === m ? "on" : ""} onClick={() => onChange({ ...action, mode: m })}>
              {MODES[m][0]}
            </button>
          ))}
        </div>
        <p className="hint">
          {notch && action.mode === "hold"
            ? "Un cran ne se maintient pas : le layer s’active et se désactive aussitôt. Choisis un autre mode."
            : MODES[action.mode][1]}
        </p>
      </>
    );
  } else if (action?.type === "profile") {
    detail = <ProfileChoice profiles={profiles} action={action} onChange={onChange} />;
  } else if (action?.type === "disabled") {
    detail = <p className="hint flush">L’entrée ne fait rien sur {L.name}, même si un layer inférieur la définit.</p>;
  } else {
    detail = (
      <p className="hint flush">
        {layer === 0 ? (
          `Pas d’action : l’entrée garde son rôle d’origine (${signalRole(signal) || "son signal"}), comme sans Neuron.`
        ) : below ? (
          <>
            Reprend l’action de {profile.layers[below.from].name} : <b>{actionLabel(below.action, profile)}</b>.
          </>
        ) : (
          "Rien ne la définit en dessous : elle garde son rôle d’origine."
        )}
      </p>
    );
  }

  const effective = resolve(profile, device, input, layer, signal);
  const media = !recording && state.action?.type === "media" ? state.action.media : null;
  const bigLabel = recording ? "…" : state.label || "—";
  return (
    <div className={recording ? "recording" : ""}>
      {head}
      <div className="well" style={{ "--c": state.t ?? state.c } as React.CSSProperties}>
        <span
          className={`cap ${state.st} ${!media && [...bigLabel].length > 3 ? "long" : ""}`}
          style={{ "--c": state.c, ...(state.t ? { "--t": state.t } : {}) } as React.CSSProperties}
          title={media ? MEDIA[media][0] : undefined}
        >
          {media ? <MediaIcon media={media} /> : <span className="lab">{bigLabel}</span>}
        </span>
        <small>
          {recording ? (
            "Appuie sur une touche ou une combinaison"
          ) : (
            <>
              sur <b>{L.name}</b>
              {state.st.includes("inh") && state.from !== undefined
                ? ` · hérité de ${profile.layers[state.from].name}`
                : state.st === "nat"
                  ? " · rôle d’origine"
                  : ""}
            </>
          )}
        </small>
      </div>
      {setup && <SetupNote {...setup} />}
      {shared > 1 && (
        <div className="note">
          {shared} touches envoient {signalLabel(signal)} : Neuron ne peut pas les distinguer, elles font la même chose.
          Pour les séparer, donne-leur des codes différents dans le logiciel du clavier (⇧ droit pour l’une, ⇧ gauche
          pour l’autre…).
        </div>
      )}
      <div className="sh">Action sur {L.name}</div>
      <div className="tiles five" style={{ "--c": layerColor(layer) } as React.CSSProperties}>
        {TILES.map(([t, icon, name]) => (
          <button
            key={t}
            className={`tl ${tile === t ? "on" : ""}`}
            disabled={t === "device" && tile !== "device" && !firstDevice}
            onClick={() => setTile(t)}
          >
            <Icon name={icon} />
            {t === "inherit" && layer === 0 ? "Origine" : name}
          </button>
        ))}
      </div>
      <div className="dtl">{detail}</div>
      {signal === "key:caps_lock" && (
        <p className="hint">
          Dès qu’un layer lui donne une action, Neuron prend Verr. Maj de cet appareil tant qu’il tourne. Sur les autres
          layers, elle verrouille toujours les majuscules.
        </p>
      )}
      {signal === "button:1" && layer === 0 && (
        <p className="hint">
          Garde un autre moyen de cliquer (trackpad, autre souris) avant de changer le clic gauche.
        </p>
      )}
      <div className="sh">À travers les layers</div>
      <div className="tlx">
        {[...profile.layers.keys()].reverse().map((i) => {
          const a = own(profile, i, device, input, signal);
          return (
            <div
              key={profile.layers[i].id}
              className={`row ${i === layer ? "cur" : ""} ${effective?.from === i ? "use" : ""}`}
              style={{ "--c": layerColor(i) } as React.CSSProperties}
            >
              <i />
              <span className="nm">{profile.layers[i].name}</span>
              <span className={`v ${a ? "" : "dim"}`}>{a ? actionLabel(a, profile) : "hérite"}</span>
            </div>
          );
        })}
        <div className={`row nat ${effective ? "" : "use"}`}>
          <i />
          <span className="nm">Rôle d’origine</span>
          <span className="v dim">{signalRole(signal, true) || "—"}</span>
        </div>
      </div>
    </div>
  );
}

/** The layer being edited, when no input is selected. */
export function LayerSummary({ name }: { name: string }) {
  return (
    <div className="idle">
      <Icon name="keys" />
      <p>
        Clique une touche ou un bouton pour choisir ce qu’il fait sur <b>{name}</b>.
      </p>
    </div>
  );
}

/** The fields of an action that inputs and shortcuts share: keys, mouse button, text, script. */
export function ActionDetail({
  action,
  recording,
  onChange,
  onPick,
  onRecord,
  modifiers = true,
  hint,
}: {
  action: Action;
  recording: boolean;
  /** Offer modifier toggles with the key. */
  modifiers?: boolean;
  /** In place of the hint under a key. */
  hint?: string;
  /** `typing` saves a little later. */
  onChange: (action: Action, typing?: boolean) => void;
  onPick: () => void;
  onRecord: (on: boolean) => void;
}) {
  if (action.type === "keys" || action.type === "media") {
    // A modifier alone is a key of its own, such as ⌘ tapped twice.
    const key =
      action.type === "media"
        ? action.media
        : (mainKey(action.keys) ?? (action.keys.length === 1 ? action.keys[0] : null));
    return (
      <>
        {modifiers && (
          <>
            <div className="flabel">Modificateurs</div>
            <Modifiers action={action} onToggle={(k) => onChange(toggleModifier(action, k) ?? action)} />
          </>
        )}
        <div className="flabel" style={{ marginTop: modifiers ? 12 : 0 }}>
          Touche
        </div>
        <div className="keyrow">
          <button className="keysel" title="Choisir dans la liste" onClick={onPick}>
            {recording ? (
              <span className="listen">Appuie sur une touche…</span>
            ) : key ? (
              <>
                <kbd>{MEDIA[key] ? <MediaIcon media={key} /> : keyLabel(key)}</kbd>
                <span className="kn">{keyName(key)}</span>
              </>
            ) : (
              <span className="kn dim">Modificateur seul</span>
            )}
            <Icon name="chevronDown" />
          </button>
          <button
            className={`capbtn ${recording ? "on" : ""}`}
            title={recording ? "Annuler la capture" : "Capturer au clavier"}
            onClick={() => onRecord(!recording)}
          >
            <i />
          </button>
        </div>
        <p className="hint">
          {hint
            ? hint
            : action.type === "media"
              ? "Touche multimédia : elle part seule, sans modificateur, comme les touches de lecture et de volume du Mac."
              : "Choisis dans la liste ou capture au clavier. Neuron envoie la position de la touche, quelle que soit la disposition du clavier."}
        </p>
      </>
    );
  }
  if (action.type === "button" || action.type === "scroll") {
    return (
      <>
        <div className="bgrid">
          {[1, 2, 3, 4, 5].map((b) => (
            <button
              key={b}
              className={action.type === "button" && action.button === b ? "on" : ""}
              onClick={() => onChange({ type: "button", button: b })}
            >
              {buttonName(b)}
            </button>
          ))}
        </div>
        <div className="flabel scroll">Défiler</div>
        <div className="bgrid four">
          {SCROLLS.map(([direction, arrow, name]) => (
            <button
              key={direction}
              title={name}
              className={action.type === "scroll" && action.direction === direction ? "on" : ""}
              onClick={() => onChange({ type: "scroll", direction })}
            >
              {arrow}
            </button>
          ))}
        </div>
        {action.type === "scroll" && (
          <p className="hint">
            Un cran de molette dans ce sens à chaque déclenchement, et à chaque répétition d’une touche maintenue.
          </p>
        )}
      </>
    );
  }
  if (action.type === "text") {
    return (
      <>
        <textarea
          className="field"
          rows={2}
          autoFocus
          placeholder="Texte à taper"
          value={action.text}
          onChange={(e) => onChange({ type: "text", text: e.target.value }, true)}
        />
        <p className="hint">Tapé tel quel, accents et symboles compris, quelle que soit la disposition du clavier.</p>
      </>
    );
  }
  if (action.type === "script") {
    return (
      <>
        <textarea
          className="field code"
          rows={4}
          autoFocus
          spellCheck={false}
          placeholder='chars.next(event, "éèêë")'
          value={action.code}
          onChange={(e) => onChange({ type: "script", code: e.target.value }, true)}
        />
        <p className="hint">
          Du JavaScript, le corps d’une fonction qui reçoit <code>event</code>. Les modules du dossier
          <code> scripts</code> et l’API <code>neuron</code> sont disponibles.
        </p>
      </>
    );
  }
  return null;
}
