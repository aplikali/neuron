/** The layers a Dygma keyboard holds in its memory, edited key by key: a key, with modifiers, one
 * of its layers, one of the superkeys or macros it holds, transparent or nothing. Its other keys
 * (keys that do one thing tapped and another held, one-shot keys…) are kept as they are until
 * replaced. Nothing reaches the keyboard until the user saves. Laid out as the profiles are: the
 * keyboard in the middle, the key selected on the right, the keyboard's details when none is. */

import { useCallback, useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { api, type DeviceStatus, type KeymapKey, type KeymapStatus } from "../api";
import { Icon, type IconName } from "../icons";
import { layerColor } from "../shared";
import { CapButton, type CapState } from "./Board";
import { deviceId } from "./device";
import { KEYBOARD_MODES, defyDrawing } from "./drawings";
import { useFit } from "./fit";
import { toggleModifier } from "./Inspector";
import { KeyPicker, Modifiers } from "./KeyPicker";
import { Caps, keyText, keyWords } from "./keymapKeys";
import { MEDIA, MediaIcon, keyLabel, keyName, sortKeys } from "./keys";
import { LayerChips, useLayerName } from "./layerNames";
import { Rename, Switcher } from "./Switcher";
import type { Action } from "./profile";

/** What a key can be, as the inspector offers it. */
const TYPES: [string, IconName, string][] = [
  ["keys", "keys", "Touche"],
  ["layer", "layers", "Layer"],
  ["superkey", "split", "Superkey"],
  ["macro", "text", "Macro"],
  ["transparent", "inherit", "Transparente"],
  ["disabled", "off", "Aucune"],
];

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

/** The superkeys or macros a key can play: those the keyboard holds, numbered from 1, and apart the
 * one the key plays when the keyboard holds no such superkey or macro. */
function Stored({ count, number, onPick }: { count: number; number: number; onPick: (number: number) => void }) {
  const numbers = Array.from({ length: count }, (_, i) => i + 1);
  return (
    <div className="bgrid five">
      {[...numbers, ...(number > count ? [number] : [])].map((n) => (
        <button key={n} className={n === number ? "on" : ""} onClick={() => onPick(n)}>
          {n}
        </button>
      ))}
    </div>
  );
}

export function KeymapEditor({
  device,
  deviceName,
  switcher,
  chips,
  info,
  notice,
  onRename,
  onSaved,
}: {
  device: DeviceStatus;
  /** The device's name, as the switcher shows it. */
  deviceName: string;
  /** The device switcher, first in the header. */
  switcher: ReactNode;
  /** The device's battery, last in the header. */
  chips: ReactNode;
  /** The keyboard's details and settings, on the right while no key is selected. */
  info: ReactNode;
  /** Under the header: a save of the device page that failed. */
  notice: ReactNode;
  /** Names layer `n` (from 1); an empty name removes the name. */
  onRename: (n: number, name: string) => void;
  onSaved: () => void;
}) {
  const id = deviceId(device);
  const [keymap, setKeymap] = useState<KeymapStatus | null>(null);
  const [draft, setDraft] = useState<KeymapKey[][] | null>(null);
  const [layer, setLayer] = useState<number | null>(null);
  const [selected, setSelected] = useState<number | null>(null);
  const [picker, setPicker] = useState(false);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { name, given } = useLayerName(id);
  const words = (key: KeymapKey) => keyWords(key, name);
  const box = useRef<HTMLDivElement>(null);
  const desk = useRef<HTMLDivElement>(null);
  useFit(box, desk, `${id}/${keymap ? "ready" : ""}`);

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

  const frame = (color: string, header: ReactNode, body: ReactNode, aside: ReactNode) => (
    <>
      <section className="stage" style={{ "--lc": color } as CSSProperties}>
        <header className="shead" data-tauri-drag-region>
          {switcher}
          {header}
          {chips}
        </header>
        {notice}
        {body}
      </section>
      <aside className="insp">{aside}</aside>
    </>
  );
  if (!keymap || !draft || layer === null) {
    const why = error ?? (reachable ? null : "Le clavier ne répond pas : Bazecor l’utilise peut-être.");
    return frame(
      layerColor(0),
      null,
      <div className="deskwrap">{why && <p className="hint warn">{why}</p>}</div>,
      info,
    );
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
  const title = name(layer + 1);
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
  const drawing = defyDrawing((p) => ({ id: `pos_${p}`, label: words(draft[layer][p]) }));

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
  const showLayer = (n: number) => {
    setLayer(n);
    setPicker(false);
  };

  const lead = <span className="ldot" style={{ "--c": color } as CSSProperties} />;
  const header =
    renaming !== null ? (
      <Rename
        lead={lead}
        value={renaming}
        onChange={setRenaming}
        onDone={() => {
          // The name a layer has without one is no name.
          const next = renaming.trim() === `Layer ${layer + 1}` ? "" : renaming.trim();
          if (next !== (given(layer + 1) ?? "")) onRename(layer + 1, next);
          setRenaming(null);
        }}
      />
    ) : (
      <Switcher lead={lead} title={title}>
        {(close) => (
          <>
            <div className="mh">Layers du clavier</div>
            {draft.map((_, n) => (
              <button
                key={n}
                className={`opt ${n === layer ? "on" : ""}`}
                onClick={() => {
                  showLayer(n);
                  close();
                }}
              >
                <span className="mdot" style={{ background: layerColor(n) }} />
                <span className="nm">{name(n + 1)}</span>
                {n === base && <span className="tag">départ</span>}
                {changed(n) && <span className="tag">modifié</span>}
                {n === layer && (
                  <span className="ck">
                    <Icon name="check" />
                  </span>
                )}
              </button>
            ))}
            <div className="msep" />
            <button
              className="opt"
              onClick={() => {
                close();
                setRenaming(title);
              }}
            >
              <span className="nm">Renommer « {title} »</span>
            </button>
          </>
        )}
      </Switcher>
    );

  const board = (
    <>
      <div className="deskwrap" ref={box}>
        <div className="desk" ref={desk}>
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
        </div>
      </div>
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
    </>
  );

  if (selected === null) {
    const idle = (
      <>
        <div className="idle kmidle">
          <Icon name="keys" />
          <p>
            Clique une touche pour choisir ce qu’elle fait sur <b>{title}</b>.
          </p>
        </div>
        {info}
      </>
    );
    return frame(color, header, board, idle);
  }

  const key = draft[layer][selected];
  const was = keymap.layers[layer][selected];
  const kind = key.type === "media" ? "keys" : key.type;
  const action = asAction(key);
  const pick = (next: Action | null) => {
    const picked = fromAction(next);
    if (picked) set(picked);
  };
  const main = key.type === "media" ? key.media : key.type === "keys" ? key.keys[key.keys.length - 1] : null;
  const cap = state(selected);
  const media = cap.action?.type === "media" ? cap.action.media : null;
  const label = cap.label || "—";

  let detail: ReactNode;
  if (main) {
    detail = (
      <>
        <div className="flabel">Modificateurs</div>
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
    );
  } else if (key.type === "layer") {
    detail = (
      <>
        <LayerChips device={id} count={draft.length} value={key.layer} onPick={(n) => set({ ...key, layer: n })} />
        <div className="seg">
          {KEYBOARD_MODES.map(([mode, modeName]) => (
            <button key={mode} className={key.mode === mode ? "on" : ""} onClick={() => set({ ...key, mode })}>
              {modeName}
            </button>
          ))}
        </div>
        <p className="hint">{LAYER_HINTS[key.mode]}</p>
      </>
    );
  } else if (key.type === "superkey") {
    detail = (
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
    );
  } else if (key.type === "macro") {
    detail = (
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
    );
  } else if (key.type === "transparent") {
    detail =
      layer === base ? (
        <p className="hint flush">Le layer du dessous décide.</p>
      ) : (
        <p className="hint flush">
          Le layer du dessous décide : <b>{words(below(selected))}</b> depuis le layer de départ.
        </p>
      );
  } else if (key.type === "disabled") {
    detail = <p className="hint flush">La touche ne fait rien sur {title}, même si un layer du dessous la définit.</p>;
  } else {
    detail = (
      <p className="hint flush">
        {words(key)} : réglée avec le logiciel du clavier, Neuron la garde telle quelle. Choisis autre chose pour la
        remplacer.
      </p>
    );
  }

  const inspector = (
    <>
      <div className="ey">{deviceName}</div>
      <div className="ih">{words(keymap.layers[base][selected])}</div>
      <div className="well" style={{ "--c": color } as CSSProperties}>
        <span
          className={`cap ${cap.st} ${!media && [...label].length > 3 ? "long" : ""}`}
          style={{ "--c": color } as CSSProperties}
        >
          {media ? <MediaIcon media={media} /> : <span className="lab">{label}</span>}
        </span>
        <small>
          sur <b>{title}</b>
          {!same(key, was) ? " · modifiée" : key.type === "transparent" && layer !== base ? " · transparente" : ""}
        </small>
      </div>
      <div className="sh">Touche sur {title}</div>
      <fieldset className="kmfields" disabled={busy}>
        <div className="tiles three" style={{ "--c": color } as CSSProperties}>
          {TYPES.map(([type, icon, typeName]) => {
            const none = (type === "superkey" && !superkeys.length) || (type === "macro" && !macros.length);
            return (
              <button
                key={type}
                className={`tl ${kind === type ? "on" : ""}`}
                disabled={none && kind !== type}
                title={none ? `Le clavier n’a aucune ${typeName.toLowerCase()} : crée-les avec Bazecor.` : undefined}
                onClick={() => {
                  if (kind === type) return;
                  if (type === "keys") setPicker(true);
                  else if (type === "layer") set({ type: "layer", layer: 2, mode: "hold" });
                  else if (type === "superkey" || type === "macro") set({ type, number: 1 });
                  else if (type === "transparent" || type === "disabled") set({ type });
                }}
              >
                <Icon name={icon} />
                {typeName}
              </button>
            );
          })}
        </div>
        <div className="dtl">{detail}</div>
        {!same(key, was) && (
          <button className="linkbtn" onClick={() => set(was)}>
            Rétablir « {words(was)} »
          </button>
        )}
      </fieldset>
      <div className="sh">À travers les layers</div>
      <div className="tlx">
        {[...draft.keys()].reverse().map((n) => {
          const k = draft[n][selected];
          return (
            <div
              key={n}
              className={`row pick ${n === layer ? "cur" : ""}`}
              style={{ "--c": layerColor(n) } as CSSProperties}
              onClick={() => showLayer(n)}
            >
              <i />
              <span className="nm">{name(n + 1)}</span>
              <span className={`v ${k.type === "transparent" ? "dim" : ""}`}>
                {k.type === "transparent" ? "transparente" : words(k)}
              </span>
            </div>
          );
        })}
      </div>
      {picker && (
        <KeyPicker
          action={action}
          color={color}
          subtitle={`${deviceName} · ${title}`}
          onPick={(k) => {
            set(pickFor(key, k));
            setPicker(false);
          }}
          onToggleModifier={(k) => pick(toggleModifier(action, k))}
          onClose={() => setPicker(false)}
        />
      )}
    </>
  );
  return frame(color, header, board, inspector);
}
