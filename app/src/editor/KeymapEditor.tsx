/** The layers a Dygma keyboard holds in its memory, edited key by key: a key, with modifiers, one
 * of its layers, one of the superkeys or macros it holds, transparent or nothing. Its other keys
 * (keys that do one thing tapped and another held, one-shot keys…) are kept as they are until
 * replaced. Nothing reaches the keyboard until the user saves. */

import { useCallback, useEffect, useState } from "react";
import { api, type DeviceStatus, type KeymapKey, type KeymapStatus } from "../api";
import { layerColor } from "../shared";
import { CapButton, type CapState } from "./Board";
import { deviceId } from "./device";
import { KEYBOARD_MODES, defyDrawing } from "./drawings";
import { toggleModifier } from "./Inspector";
import { KeyPicker, Modifiers } from "./KeyPicker";
import { MEDIA, MediaIcon, keyLabel, keyName, sortKeys } from "./keys";
import { Icon } from "../icons";
import type { Action } from "./profile";

const SPECIAL: Record<string, [string, string]> = {
  dual_use: ["2×", "Touche double"],
  one_shot: ["1×", "Touche à un coup"],
  led: ["LED", "Effet lumineux"],
  other: ["•", "Touche spéciale"],
};

/** What a key can be, as the key card offers it. */
const TYPES = [
  ["keys", "Touche"],
  ["layer", "Layer"],
  ["superkey", "Superkey"],
  ["macro", "Macro"],
  ["transparent", "Transparente"],
  ["disabled", "Aucune"],
] as const;

/** A superkey's gestures, in the keyboard's order. */
const GESTURES = ["Appui", "Maintien", "Appui puis maintien", "Double appui", "Double appui puis maintien"];

/** How the keymap's layer keys work, by mode. */
const LAYER_HINTS: Record<string, string> = {
  hold: "Le layer est actif tant que la touche est maintenue.",
  toggle: "Chaque appui active ou désactive le layer.",
  move_to: "Le clavier passe sur ce layer et y reste.",
};

/** A key or a media key, as the key picker and the modifiers take it. */
function asAction(key: KeymapKey | null): Action | undefined {
  if (key?.type === "keys") return { type: "keys", keys: key.keys };
  if (key?.type === "media") return { type: "media", media: key.media };
  return undefined;
}

/** A key or a media key picked in the key picker. */
function fromAction(action: Action | null): KeymapKey | null {
  if (action?.type === "keys") return { type: "keys", keys: action.keys };
  if (action?.type === "media") return { type: "media", media: action.media };
  return null;
}

/** `picked` in the key picker, for `key`: it replaces the key, and the modifiers held along with
 * it stay. The last of `keys` is the key, as the keyboard holds it (a Shift key alone too). */
function pickFor(key: KeymapKey | null, picked: string): KeymapKey {
  if (MEDIA[picked]) return { type: "media", media: picked };
  const held = key?.type === "keys" ? key.keys.slice(0, -1).filter((k) => k !== picked) : [];
  return { type: "keys", keys: [...sortKeys(held), picked] };
}

function same(a: KeymapKey, b: KeymapKey): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

/** A key as a cap shows it. */
function keyText(key: KeymapKey): string {
  switch (key.type) {
    case "keys":
      return key.keys.map(keyLabel).join("");
    case "layer":
      return `L${key.layer}`;
    case "media":
      return keyLabel(key.media);
    case "superkey":
      return `SK${key.number}`;
    case "macro":
      return `M${key.number}`;
    case "transparent":
      return "";
    case "disabled":
      return "⊘";
    case "special":
      return SPECIAL[key.kind][0];
  }
}

/** A key in words. */
function keyWords(key: KeymapKey): string {
  switch (key.type) {
    case "keys":
      return key.keys.map(keyName).join(" + ");
    case "layer":
      return `Layer ${key.layer} · ${KEYBOARD_MODES.find(([m]) => m === key.mode)?.[1] ?? key.mode}`;
    case "media":
      return keyName(key.media);
    case "superkey":
      return `Superkey ${key.number}`;
    case "macro":
      return `Macro ${key.number}`;
    case "transparent":
      return "Transparente";
    case "disabled":
      return "Aucune";
    case "special":
      return SPECIAL[key.kind][1];
  }
}

/** Keys as small caps, in a row. */
function Caps({ keys }: { keys: KeymapKey[] }) {
  return (
    <span className="kmcaps">
      {keys.map((key, i) => (
        <kbd key={i}>{keyText(key)}</kbd>
      ))}
    </span>
  );
}

/** The superkeys or macros a key can play: those the keyboard holds, numbered from 1, and apart the
 * one the key plays when the keyboard holds no such superkey or macro. */
function Stored({ count, number, onPick }: { count: number; number: number; onPick: (number: number) => void }) {
  const numbers = Array.from({ length: count }, (_, i) => i + 1);
  return (
    <div className="bgrid five scroll">
      {[...numbers, ...(number > count ? [number] : [])].map((n) => (
        <button key={n} className={n === number ? "on" : ""} onClick={() => onPick(n)}>
          {n}
        </button>
      ))}
    </div>
  );
}

export function KeymapEditor({ device, onSaved }: { device: DeviceStatus; onSaved: () => void }) {
  const id = deviceId(device);
  const [keymap, setKeymap] = useState<KeymapStatus | null>(null);
  const [draft, setDraft] = useState<KeymapKey[][] | null>(null);
  const [layer, setLayer] = useState<number | null>(null);
  const [selected, setSelected] = useState<number | null>(null);
  const [picker, setPicker] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const show = useCallback((status: KeymapStatus) => {
    setError(null);
    setKeymap(status);
    setDraft(status.layers);
    // Starts on the layer the keyboard starts on.
    setLayer((shown) => shown ?? status.default - 1);
  }, []);
  // Reads the keyboard once it answers, and again after a scan could not reach it (Bazecor holding
  // its serial port, for instance) if it could not be read then. A draft stays meanwhile.
  const reachable = !!device.onboard;
  useEffect(() => {
    if (!reachable || keymap) return;
    api.keymap(id).then(show, (e) => setError(String(e)));
  }, [id, show, reachable, keymap]);

  if (!keymap || !draft || layer === null) {
    const why = error ?? (reachable ? null : "Le clavier ne répond pas : Bazecor l’utilise peut-être.");
    return <div className="keymap">{why && <p className="hint warn">{why}</p>}</div>;
  }
  /** The keys changed, each with the key read there. */
  const changes = draft.flatMap((keys, n) =>
    keys.flatMap((key, position) => {
      const was = keymap.layers[n][position];
      return same(key, was) ? [] : [{ layer: n + 1, position, was, key }];
    }),
  );
  const changed = (n: number) => changes.some((change) => change.layer === n + 1);
  const count = changes.length;
  const { superkeys, macros } = keymap;
  const color = layerColor(layer);
  const base = keymap.default - 1;
  /** What a transparent key shows through: the default layer's key, or layer 1's under it. */
  const below = (p: number): KeymapKey =>
    [base, 0].map((n) => draft[n][p]).find((key) => key.type !== "transparent") ?? { type: "transparent" };

  const state = (p: number): CapState => {
    const key = draft[layer][p];
    const shown = key.type === "transparent" && layer !== base ? below(p) : key;
    const st = !same(key, keymap.layers[layer][p])
      ? "def"
      : key.type === "transparent"
        ? "nat inh"
        : key.type === "disabled"
          ? "off"
          : key.type === "layer"
            ? "lyr"
            : "nat";
    return { st, label: keyText(shown), c: color, action: asAction(shown) };
  };
  const drawing = defyDrawing((p) => ({ id: `pos_${p}`, label: keyWords(draft[layer][p]) }));

  const set = (key: KeymapKey) => {
    if (selected === null) return;
    setDraft(draft.map((keys, n) => (n === layer ? keys.map((k, p) => (p === selected ? key : k)) : keys)));
  };
  const save = () => {
    setBusy(true);
    setError(null);
    api
      .saveKeymap(id, changes)
      .then(
        (status) => {
          show(status);
          onSaved();
        },
        (e) => setError(String(e)),
      )
      .finally(() => setBusy(false));
  };
  /** Drops the changes and reads the keyboard again: after a key changed there since it was read,
   * the save refuses to overwrite it. */
  const cancel = () => {
    setDraft(keymap.layers);
    setError(null);
    setBusy(true);
    api
      .keymap(id)
      .then(show, () => {})
      .finally(() => setBusy(false));
  };
  const key = selected !== null ? draft[layer][selected] : null;
  const action = asAction(key);
  const pick = (next: Action | null) => {
    const picked = fromAction(next);
    if (picked) set(picked);
  };
  const main = key?.type === "media" ? key.media : key?.type === "keys" ? key.keys[key.keys.length - 1] : null;

  return (
    <div className="keymap">
      <div className="lchips">
        {draft.map((_, n) => (
          <button
            key={n}
            className={`lch ${n === layer ? "on" : ""}`}
            style={{ "--c": layerColor(n) } as React.CSSProperties}
            title={n === base ? "Layer de démarrage" : undefined}
            onClick={() => {
              setLayer(n);
              setPicker(false);
            }}
          >
            {n + 1}
            {n === base && <span className="tag">départ</span>}
            {changed(n) && <i />}
          </button>
        ))}
      </div>
      <div className="board" style={{ width: drawing.w, height: drawing.h }}>
        {drawing.body}
        {drawing.caps.map((cap) => {
          const p = Number(cap.id.slice(4));
          return (
            <CapButton
              key={cap.id}
              cap={cap}
              state={state(p)}
              selected={p === selected}
              onSelect={() => setSelected(p === selected ? null : p)}
              style={{
                position: "absolute",
                left: cap.x,
                top: cap.y,
                ...(cap.rot ? { transform: `rotate(${cap.rot}deg)` } : {}),
              }}
            />
          );
        })}
      </div>
      {key && selected !== null && (
        <div className="card kmkey" style={{ "--c": color } as React.CSSProperties}>
          <fieldset disabled={busy}>
            <div className="ctitle">Layer {layer + 1}</div>
            <div className="seg">
              {TYPES.map(([type, name]) => {
                const none = (type === "superkey" && !superkeys.length) || (type === "macro" && !macros.length);
                return (
                  <button
                    key={type}
                    className={key.type === type || (type === "keys" && key.type === "media") ? "on" : ""}
                    disabled={none && key.type !== type}
                    title={none ? `Le clavier n’a aucune ${name.toLowerCase()} : crée-les avec Bazecor.` : undefined}
                    onClick={() => {
                      if (key.type === type || (type === "keys" && key.type === "media")) return;
                      if (type === "keys") setPicker(true);
                      else if (type === "layer") set({ type: "layer", layer: 2, mode: "hold" });
                      else if (type === "superkey" || type === "macro") set({ type, number: 1 });
                      else set({ type });
                    }}
                  >
                    {name}
                  </button>
                );
              })}
            </div>
            {main && (
              <>
                <div className="flabel scroll">Modificateurs</div>
                <Modifiers action={action} onToggle={(k) => pick(toggleModifier(action, k))} />
                <div className="flabel scroll">Touche</div>
                <div className="keyrow">
                  <button className="keysel" title="Choisir dans la liste" onClick={() => setPicker(true)}>
                    <kbd>{MEDIA[main] ? <MediaIcon media={main} /> : keyLabel(main)}</kbd>
                    <span className="kn">{keyName(main)}</span>
                    <Icon name="chevronDown" />
                  </button>
                </div>
              </>
            )}
            {key.type === "layer" && (
              <>
                <div className="bgrid five scroll">
                  {draft.map((_, n) => (
                    <button
                      key={n}
                      className={key.layer === n + 1 ? "on" : ""}
                      onClick={() => set({ ...key, layer: n + 1 })}
                    >
                      {n + 1}
                    </button>
                  ))}
                </div>
                <div className="seg modes">
                  {KEYBOARD_MODES.map(([mode, name]) => (
                    <button key={mode} className={key.mode === mode ? "on" : ""} onClick={() => set({ ...key, mode })}>
                      {name}
                    </button>
                  ))}
                </div>
                <p className="hint">{LAYER_HINTS[key.mode]}</p>
              </>
            )}
            {key.type === "superkey" && (
              <>
                <Stored count={superkeys.length} number={key.number} onPick={(number) => set({ ...key, number })} />
                {superkeys[key.number - 1] ? (
                  <div className="rows kmstored">
                    {superkeys[key.number - 1].map(
                      (gesture, i) =>
                        gesture && (
                          <div key={i} className="r">
                            <span>{GESTURES[i]}</span>
                            <Caps keys={[gesture]} />
                          </div>
                        ),
                    )}
                  </div>
                ) : (
                  <p className="hint warn">Le clavier n’a pas de superkey {key.number} : crée-la avec Bazecor.</p>
                )}
              </>
            )}
            {key.type === "macro" && (
              <>
                <Stored count={macros.length} number={key.number} onPick={(number) => set({ ...key, number })} />
                {macros[key.number - 1]?.length === 0 ? (
                  <p className="hint">La macro {key.number} ne tape rien.</p>
                ) : macros[key.number - 1] ? (
                  <div className="rows kmstored">
                    <div className="r">
                      <span>Tape</span>
                      <Caps keys={macros[key.number - 1]} />
                    </div>
                  </div>
                ) : (
                  <p className="hint warn">Le clavier n’a pas de macro {key.number} : crée-la avec Bazecor.</p>
                )}
              </>
            )}
            {key.type === "transparent" && <p className="hint">Le layer du dessous décide.</p>}
            {key.type === "special" && (
              <p className="hint">
                {keyWords(key)} : réglée avec le logiciel du clavier, Neuron la garde telle quelle. Choisis autre chose
                pour la remplacer.
              </p>
            )}
            {!same(key, keymap.layers[layer][selected]) && (
              <button className="linkbtn" onClick={() => set(keymap.layers[layer][selected])}>
                Rétablir « {keyWords(keymap.layers[layer][selected])} »
              </button>
            )}
          </fieldset>
        </div>
      )}
      {(count > 0 || error) && (
        <div className="kmbar">
          {count > 0 && (
            <>
              <span>
                {count} {count > 1 ? "touches modifiées" : "touche modifiée"}
              </span>
              <button className="act-btn quiet" disabled={busy} onClick={cancel}>
                Annuler
              </button>
              <button className="act-btn" disabled={busy} onClick={save}>
                {busy ? "Écriture…" : "Enregistrer dans le clavier"}
              </button>
            </>
          )}
          {error && <p className="hint warn">Impossible d’écrire dans le clavier : {error}</p>}
        </div>
      )}
      {picker && selected !== null && (
        <KeyPicker
          action={action}
          color={color}
          subtitle={`${device.name} · layer ${layer + 1}`}
          onPick={(k) => {
            set(pickFor(key, k));
            setPicker(false);
          }}
          onToggleModifier={(k) => pick(toggleModifier(action, k))}
          onClose={() => setPicker(false)}
        />
      )}
    </div>
  );
}
