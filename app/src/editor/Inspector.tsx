import { useEffect, useState } from "react";
import type { LayerMode } from "../api";
import { Icon, type IconName } from "../icons";
import { layerColor } from "../shared";
import { actionLabel, capState, type Selection } from "./Board";
import {
  DPI_RANGE,
  DPI_STEPS,
  SCROLLS,
  buttonName,
  dpiShown,
  inputLabel,
  signalLabel,
  roleOf,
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

/** The tile an action belongs to; media keys are picked with the other keys, and scrolling and DPI
 * steps with the mouse buttons. */
type Tile = Exclude<ActionType, "media" | "scroll" | "dpi" | "dpi_hold"> | "inherit";

const TILES: [Tile, IconName, string][] = [
  ["keys", "keys", "Touches"],
  ["button", "mouse", "Souris"],
  ["text", "text", "Texte"],
  ["script", "script", "Script"],
  ["layer", "layers", "Layer"],
  ["profile", "sliders", "Profil"],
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
export function InputInspector({
  profile,
  layer,
  selection,
  model,
  setupNote,
  drawing,
  deviceName,
  mouse,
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
  /** Why Neuron cannot see this input in the profile the device uses (see `DeviceSetup`). */
  setupNote?: string;
  drawing: Drawing | undefined;
  deviceName: string;
  /** The device is a mouse whose DPI stages Neuron can move. */
  mouse: boolean;
  recording: boolean;
  /** A new action, or `null` to inherit; `typing` saves a little later. */
  onChange: (action: Action | null, typing?: boolean) => void;
  onPick: () => void;
  onRecord: (on: boolean) => void;
}) {
  const { device, input } = selection;
  const L = profile.layers[layer];
  // A key that only tells itself apart from another one shows as the key it stands for.
  const signal = roleOf(input, model);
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
  const reason = setupNote ?? unsupported(signal);
  if (reason) {
    return (
      <>
        {head}
        <div className="note">{reason}</div>
      </>
    );
  }

  const action = own(profile, layer, device, input);
  const state = capState(profile, device, input, signal, layer);
  const below = layer > 0 ? resolve(profile, device, input, layer - 1) : null;
  const tile: Tile = !action
    ? "inherit"
    : action.type === "media"
      ? "keys"
      : action.type === "scroll" || action.type === "dpi" || action.type === "dpi_hold"
        ? "button"
        : action.type;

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
    else if (t === "disabled") onChange({ type: "disabled" });
    else if (t === "layer") {
      const target = profile.layers.find((_, i) => i > 0 && i !== layer) ?? profile.layers[0];
      onChange({ type: "layer", layer: target.id, mode: notch ? "toggle" : "hold" });
    }
  };

  let detail;
  if (action && ["keys", "media", "button", "scroll", "dpi", "dpi_hold", "text", "script"].includes(action.type)) {
    detail = (
      <ActionDetail
        action={action}
        recording={recording}
        dpi={mouse}
        held={!notch}
        onChange={onChange}
        onPick={onPick}
        onRecord={onRecord}
      />
    );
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

  const effective = resolve(profile, device, input, layer);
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
      {shared > 1 && (
        <div className="note">
          {shared} touches envoient {signalLabel(signal)} : Neuron ne peut pas les distinguer, elles font la même chose.
          Pour les séparer, donne-leur des codes différents dans le logiciel du clavier (⇧ droit pour l’une, ⇧ gauche
          pour l’autre…).
        </div>
      )}
      <div className="sh">Action sur {L.name}</div>
      <div className="tiles" style={{ "--c": layerColor(layer) } as React.CSSProperties}>
        {TILES.map(([t, icon, name]) => (
          <button key={t} className={`tl ${tile === t ? "on" : ""}`} onClick={() => setTile(t)}>
            <Icon name={icon} />
            {t === "inherit" && layer === 0 ? "Origine" : name}
          </button>
        ))}
      </div>
      <div className="dtl">{detail}</div>
      {signal === "button:1" && layer === 0 && (
        <p className="hint">
          Garde un autre moyen de cliquer (trackpad, autre souris) avant de changer le clic gauche.
        </p>
      )}
      <div className="sh">À travers les layers</div>
      <div className="tlx">
        {[...profile.layers.keys()].reverse().map((i) => {
          const a = own(profile, i, device, input);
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
  dpi = false,
  held = true,
  hint,
}: {
  action: Action;
  recording: boolean;
  /** Offer modifier toggles with the key. */
  modifiers?: boolean;
  /** Offer the DPI steps with the mouse buttons: the input belongs to a mouse. */
  dpi?: boolean;
  /** The action lasts while the input is held: not on a wheel notch, nor on a release or a double
   * tap. */
  held?: boolean;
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
  if (action.type === "button" || action.type === "scroll" || action.type === "dpi" || action.type === "dpi_hold") {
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
        {(dpi || action.type === "dpi" || action.type === "dpi_hold") && (
          <>
            <div className="flabel scroll">Palier DPI</div>
            <div className="bgrid">
              {DPI_STEPS.map(({ step, button, name }) => (
                <button
                  key={step}
                  title={name}
                  className={action.type === "dpi" && action.step === step ? "on" : ""}
                  onClick={() => onChange({ type: "dpi", step })}
                >
                  {button}
                </button>
              ))}
            </div>
            {(held || action.type === "dpi_hold") && (
              <>
                <div className="flabel scroll">DPI maintenue</div>
                <div className="bgrid dpihold">
                  <button
                    className={action.type === "dpi_hold" ? "on" : ""}
                    onClick={() => action.type !== "dpi_hold" && onChange({ type: "dpi_hold", dpi: 400 })}
                  >
                    Précision
                  </button>
                  {action.type === "dpi_hold" && (
                    <DpiField dpi={action.dpi} onChange={(dpi) => onChange({ type: "dpi_hold", dpi }, true)} />
                  )}
                </div>
              </>
            )}
          </>
        )}
        {action.type === "scroll" && (
          <p className="hint">
            Un cran de molette dans ce sens à chaque déclenchement, et à chaque répétition d’une touche maintenue.
          </p>
        )}
        {action.type === "dpi" && (
          <p className="hint">{dpiShown(action.step).hint} Les paliers sont ceux du profil que la souris utilise.</p>
        )}
        {action.type === "dpi_hold" && (
          <p className="hint">
            Tant que l’entrée est maintenue, la souris passe à cette DPI, puis revient à celle d’avant au relâchement.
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

/** The DPI of a `dpi_hold` action. What is typed is kept while it is not a DPI the field takes yet
 * ("4" on the way to "400"). */
function DpiField({ dpi, onChange }: { dpi: number; onChange: (dpi: number) => void }) {
  const [text, setText] = useState(String(dpi));
  // Another action shown in the same place, such as another shortcut's: its DPI.
  useEffect(() => setText((typed) => (Number(typed) === dpi ? typed : String(dpi))), [dpi]);
  const [min, max] = DPI_RANGE;
  return (
    <label className="dpival">
      <input
        className="field"
        type="number"
        min={min}
        max={max}
        step={50}
        value={text}
        onChange={(e) => {
          setText(e.target.value);
          // Within the bounds, by steps of 50.
          if (e.target.value && e.target.validity.valid) onChange(Number(e.target.value));
        }}
        onBlur={() => setText(String(dpi))}
      />
      DPI
    </label>
  );
}
