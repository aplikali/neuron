/** The profiles a Razer device holds in its memory, edited button by button, on the normal layer
 * and on the Hypershift one, the layer the device uses while its Hypershift button is held: a key
 * with modifiers, a media key, a mouse button, a DPI or profile change, Hypershift, scrolling or
 * nothing. What the device's software set that Neuron does not know is kept until replaced.
 * Nothing reaches the device until the user saves. Profiles are created, renamed and deleted from
 * the profile menu. Laid out as the profiles are: the device in the middle, the button selected on
 * the right, the device's details when none is. */

import { useCallback, useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { api, type DeviceStatus, type ProfileButtons, type RazerAction } from "../api";
import { Icon, type IconName } from "../icons";
import { layerColor } from "../shared";
import { CapButton, type CapState } from "./Board";
import { deviceIcon, deviceId } from "./device";
import type { Drawing } from "./drawings";
import { useFit } from "./fit";
import { toggleModifier } from "./Inspector";
import { KeyPicker, Modifiers } from "./KeyPicker";
import { MEDIA, MediaIcon, keyLabel, keyName, mainKey } from "./keys";
import { useLayerName } from "./layerNames";
import type { Action, DeviceModel } from "./profile";
import { ConfirmItem, Rename, Switcher } from "./Switcher";

/** What a button can do, as the inspector offers it. */
const TYPES: [string, IconName, string][] = [
  ["key", "keys", "Touche"],
  ["mouse_button", "mouse", "Souris"],
  ["dpi", "bolt", "DPI"],
  ["profile", "sliders", "Profil"],
  ["hypershift", "layers", "Hypershift"],
  ["scroll", "split", "Défilement"],
  ["disabled", "off", "Aucune"],
];

/** What a keypad's keys can do: the others are a mouse's. */
const KEYPAD_TYPES = ["key", "profile", "hypershift", "disabled"];

/** The device, as the page's sentences name it. */
const WORDS = {
  mouse: { the: "la souris", of: "de la souris", in: "dans la souris", button: "bouton" },
  keypad: { the: "le pavé", of: "du pavé", in: "dans le pavé", button: "touche" },
};

/** The modifiers a key holds along with it, by their bit in the device's record. */
const MODIFIER_BITS: [number, string][] = [
  [0x01, "left_control"],
  [0x02, "left_shift"],
  [0x04, "left_alt"],
  [0x08, "left_gui"],
  [0x10, "right_control"],
  [0x20, "right_shift"],
  [0x40, "right_alt"],
  [0x80, "right_gui"],
];

/** The mouse buttons a button can be, by the device's number: the cap's label and the name. */
const MOUSE: [number, string, string][] = [
  [1, "Clic G", "Clic gauche"],
  [3, "Milieu", "Clic milieu"],
  [2, "Clic D", "Clic droit"],
  [4, "Préc.", "Précédent"],
  [5, "Suiv.", "Suivant"],
  [9, "▲", "Molette vers le haut"],
  [10, "▼", "Molette vers le bas"],
  [0x68, "‹", "Molette vers la gauche"],
  [0x69, "›", "Molette vers la droite"],
];

const DPI_STEPS: [number, string, string][] = [
  [1, "DPI+", "Palier DPI suivant"],
  [2, "DPI−", "Palier DPI précédent"],
  [6, "DPI↻", "Paliers DPI en boucle"],
];

const PROFILE_STEPS: [number, string, string][] = [
  [4, "P+", "Profil suivant"],
  [3, "P−", "Profil précédent"],
];

const SCROLLS: [number, string, string][] = [
  [0x68, "⇠", "Défilement à gauche"],
  [0x69, "⇢", "Défilement à droite"],
];

/** Buttons the drawings do not show, by the models' ids: a short name under the cap, and the full
 * one. The Naga keeps the buttons of its other side panels in each profile too. */
const UNDRAWN: Record<string, [string, string]> = {
  profile_button: ["Profil", "Bouton de profil, dessous"],
  ...Object.fromEntries(
    [2, 6].flatMap((plate) =>
      Array.from({ length: plate }, (_, i) => [
        `plate${plate}_${i + 1}`,
        [`Panneau ${plate} · ${i + 1}`, `Panneau ${plate} boutons, bouton ${i + 1}`],
      ]),
    ),
  ),
};

/** The keys of a key action: its modifiers, then the key. */
function keysOf(action: RazerAction): string[] {
  if (action.type !== "key") return [];
  const held = MODIFIER_BITS.filter(([bit, key]) => action.modifiers & bit && key !== action.key).map(([, key]) => key);
  return [...held, action.key];
}

/** A key action from keys: the last one that is no modifier, or the last one, with the others. */
function fromKeys(keys: string[]): RazerAction | null {
  const key = mainKey(keys) ?? keys[keys.length - 1];
  if (!key) return null;
  const bit = (k: string) => MODIFIER_BITS.find(([, name]) => name === k)?.[0] ?? 0;
  return { type: "key", modifiers: keys.filter((k) => k !== key).reduce((bits, k) => bits | bit(k), 0), key };
}

/** A key or a media key, as the key picker and the modifiers take it. */
function asAction(action: RazerAction): Action | undefined {
  if (action.type === "key") return { type: "keys", keys: keysOf(action) };
  if (action.type === "media") return { type: "media", media: action.media };
  return undefined;
}

/** `picked` in the key picker, for `action`: it replaces the key, and the modifiers stay. A modifier
 * that was the key, such as the right Control picked first, stays held with a key picked next. */
function pickFor(action: RazerAction, picked: string): RazerAction {
  if (MEDIA[picked]) return { type: "media", media: picked };
  const bit = (key: string) => MODIFIER_BITS.find(([, name]) => name === key)?.[0] ?? 0;
  if (action.type !== "key") return { type: "key", modifiers: 0, key: picked };
  const held = action.modifiers | (bit(picked) ? 0 : bit(action.key));
  return { type: "key", modifiers: held & ~bit(picked), key: picked };
}

/** Whether a button set to `action` clicks as the left click does. */
function clicks(action: RazerAction | undefined): boolean {
  return action?.type === "mouse_button" && action.button === 1;
}

function same(a: RazerAction, b: RazerAction): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

function named(table: [number, string, string][], value: number, short: boolean): string | undefined {
  return table.find(([v]) => v === value)?.[short ? 1 : 2];
}

/** A short label for a cap. */
function actionText(action: RazerAction): string {
  switch (action.type) {
    case "disabled":
      return "⊘";
    case "mouse_button":
      return named(MOUSE, action.button, true) ?? `B${action.button}`;
    case "key":
      return keysOf(action).map(keyLabel).join("");
    case "media":
      return keyLabel(action.media);
    case "dpi":
      return named(DPI_STEPS, action.step, true) ?? "DPI";
    case "dpi_clutch":
      return String(action.x);
    case "profile":
      return named(PROFILE_STEPS, action.step, true) ?? "P";
    case "hypershift":
      return "HS";
    case "side_scroll":
      return named(SCROLLS, action.direction, true) ?? "⇠⇢";
    case "scroll_mode":
      return "Mode";
    case "unknown":
      return "?";
  }
}

/** What a button does, in words. */
function actionWords(action: RazerAction): string {
  switch (action.type) {
    case "disabled":
      return "Aucune";
    case "mouse_button":
      return named(MOUSE, action.button, false) ?? `Bouton de souris ${action.button}`;
    case "key":
      return keysOf(action).map(keyName).join(" + ");
    case "media":
      return keyName(action.media);
    case "dpi":
      return named(DPI_STEPS, action.step, false) ?? "Changement de DPI";
    case "dpi_clutch":
      return `${action.x} DPI tant que maintenu`;
    case "profile":
      return named(PROFILE_STEPS, action.step, false) ?? "Changement de profil";
    case "hypershift":
      return "Hypershift";
    case "side_scroll":
      return named(SCROLLS, action.direction, false) ?? "Défilement horizontal";
    case "scroll_mode":
      return "Mode de défilement";
    case "unknown":
      return "Fonction Razer";
  }
}

/** The tile an action falls under. */
function kindOf(action: RazerAction): string {
  if (action.type === "media") return "key";
  if (action.type === "dpi_clutch") return "dpi";
  if (action.type === "side_scroll" || action.type === "scroll_mode") return "scroll";
  return action.type;
}

/** A profile's buttons by number: the normal layer's action, then the Hypershift layer's. */
type Layers = Record<number, [RazerAction, RazerAction]>;

function layersOf(read: ProfileButtons): Layers {
  return Object.fromEntries(read.buttons.map((b) => [b.button, [b.normal, b.hypershift]]));
}

/** The profile in use as the last scan of `device` read it, by its number: the page starts from it
 * rather than asking the device again. */
function scanned(device: DeviceStatus): Record<number, Layers> {
  const onboard = device.onboard;
  if (!onboard?.buttons.length) return {};
  return { [onboard.active]: layersOf({ profile: onboard.active, buttons: onboard.buttons }) };
}

export function RazerEditor({
  device,
  deviceName,
  model,
  drawing,
  switcher,
  chips,
  info,
  notice,
  onRename,
  onChanged,
  onRefresh,
  stale,
}: {
  device: DeviceStatus;
  /** The device's name, as the switcher shows it. */
  deviceName: string;
  model: DeviceModel;
  drawing: Drawing | undefined;
  /** The device switcher, first in the header. */
  switcher: ReactNode;
  /** The device's battery, last in the header. */
  chips: ReactNode;
  /** The device's details and settings, on the right while no button is selected. */
  info: ReactNode;
  /** Under the header: a save of the device page that failed. */
  notice: ReactNode;
  /** Names profile `n`; an empty name removes the name. */
  onRename: (n: number, name: string) => void;
  /** Neuron wrote to the device: read it again. */
  onChanged: () => void;
  /** Reads the device's status again, alone. */
  onRefresh: () => void;
  /** The device is named by its connection and shown as Neuron last read it, before the window's
   * own read: another one of its model may have taken its place, which nothing could tell before a
   * write. Nothing is written until the read. */
  stale: boolean;
}) {
  const id = deviceId(device);
  const onboard = device.onboard;
  // A keypad's keys (the Tartarus V2 Pro): no left click to keep, nor a mouse's functions.
  const keypad = device.kind === "keypad";
  const words = keypad ? WORDS.keypad : WORDS.mouse;
  const [shown, setShown] = useState<number | null>(null);
  const [hypershift, setHypershift] = useState(false);
  /** Each profile as read from the device, and as the user changed it. */
  const [read, setRead] = useState<Record<number, Layers>>(() => scanned(device));
  const [drafts, setDrafts] = useState<Record<number, Layers>>(() => scanned(device));
  const reads = useRef(read);
  reads.current = read;
  const edits = useRef(drafts);
  edits.current = drafts;
  const [selected, setSelected] = useState<number | null>(null);
  const [picker, setPicker] = useState(false);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** Why the profile shown could not be read. */
  const [unread, setUnread] = useState<string | null>(null);
  const { name, given } = useLayerName(id, "Profil");
  const box = useRef<HTMLDivElement>(null);
  const desk = useRef<HTMLDivElement>(null);

  const profiles = onboard?.profiles ?? [];
  const profile = shown !== null && profiles.includes(shown) ? shown : (onboard?.active ?? null);
  // The profile shown stays put while the mouse switches to another one: what the user edits, or
  // deletes after a second click, does not change under them.
  useEffect(() => {
    if (shown === null && profile !== null) setShown(profile);
  }, [shown, profile]);
  /** The profiles the device holds, for replies that come back after one was deleted. */
  const held = useRef(profiles);
  // While the device cannot say (asleep), the profiles it held are taken to be there still.
  if (onboard) held.current = profiles;
  // A mouse is drawn small: grown to fill the page, as the Defy does.
  useFit(box, desk, `${id}/${profile !== null && read[profile] ? "ready" : ""}`, 1.6);

  /** Takes profile `status.profile` as the device holds it. With `keep`, for a read that may come
   * while the user edits (a scan, a profile read), the buttons the user changed keep their change
   * and what was read before, so that a change on the device since still stops their save. A save's
   * reply replaces everything: it is what the device holds now. */
  const take = useCallback((status: ProfileButtons, keep: boolean) => {
    const p = status.profile;
    if (!held.current.includes(p)) return;
    setError(null);
    setUnread(null);
    const now = layersOf(status);
    const [before, draft] = [reads.current[p], edits.current[p]];
    const touched = (b: number, l: number) => {
      const [mine, was] = [draft?.[b]?.[l], before?.[b]?.[l]];
      return keep && !!mine && !!was && !same(mine, was);
    };
    const merge = (kept: Layers | undefined) =>
      Object.fromEntries(
        Object.entries(now).map(([b, layers]) => [
          b,
          layers.map((action, l) => (kept && touched(+b, l) ? kept[+b][l] : action)),
        ]),
      ) as Layers;
    const [nextRead, nextDraft] = [merge(before), merge(draft)];
    // Seen at once by a read that comes before the next render.
    reads.current = { ...reads.current, [p]: nextRead };
    edits.current = { ...edits.current, [p]: nextDraft };
    setRead((all) => ({ ...all, [p]: nextRead }));
    setDrafts((all) => ({ ...all, [p]: nextDraft }));
  }, []);
  /** Whether the user changed a button of profile `p`. */
  const edited = (p: number) =>
    Object.entries(edits.current[p] ?? {}).some(([b, layers]) =>
      layers.some((action, l) => {
        const was = reads.current[p]?.[+b]?.[l];
        return !!was && !same(action, was);
      }),
    );
  // Each scan of the device reads the profile in use again. One that could not read every button
  // leaves the page to read the profile itself, unless the user changed some of it.
  useEffect(() => {
    if (!onboard || !held.current.includes(onboard.active)) return;
    const p = onboard.active;
    if (onboard.buttons.length) {
      take({ profile: p, buttons: onboard.buttons }, true);
    } else if (reads.current[p] && !edited(p)) {
      const { [p]: _, ...rest } = reads.current;
      reads.current = rest;
      const { [p]: _edit, ...left } = edits.current;
      edits.current = left;
      setRead(({ [p]: _read, ...others }) => others);
      setDrafts(({ [p]: _draft, ...others }) => others);
    }
  }, [onboard, take]);
  const refresh = useRef(onRefresh);
  refresh.current = onRefresh;
  /** Reads profile `n`. A read that fails reads the device's status again: a mouse found asleep is
   * read again once it wakes. */
  const readProfile = useCallback(
    (n: number) => {
      setUnread(null);
      api.razerButtons(id, n).then(
        (status) => take(status, true),
        (e) => {
          setUnread(String(e));
          refresh.current();
        },
      );
    },
    [id, take],
  );
  // Reads the profile shown once the device answers, and again after a scan could not reach it, or
  // after "Annuler". Coming while the user edits, as when a mouse that woke up was also scanned,
  // the read keeps what they changed.
  const reachable = !!onboard;
  const loaded = profile !== null && !!read[profile];
  useEffect(() => {
    if (reachable && profile !== null && !loaded) readProfile(profile);
  }, [profile, reachable, loaded, readProfile]);

  const color = layerColor(hypershift ? 1 : 0);
  const frame = (header: ReactNode, body: ReactNode, aside: ReactNode) => (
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

  /** The buttons changed in each profile, each with the action read there. */
  const changes = Object.entries(drafts).flatMap(([p, layers]) =>
    Object.entries(layers).flatMap(([b, actions]) =>
      actions.flatMap((action, layer) => {
        const was = read[Number(p)]?.[Number(b)]?.[layer];
        return !was || same(action, was)
          ? []
          : [{ profile: Number(p), button: Number(b), hypershift: layer === 1, was, action }];
      }),
    ),
  );
  const changed = (n: number) => changes.some((change) => change.profile === n);
  const count = changes.length;
  // A scan may find a profile gone, deleted in Synapse for instance: its reading and its draft go,
  // and a profile made later in its slot is read afresh. Not while the device cannot say.
  const heldKey = profiles.join(",");
  useEffect(() => {
    if (!reachable) return;
    const keep = <T,>(all: Record<number, T>) =>
      Object.fromEntries(Object.entries(all).filter(([p]) => held.current.includes(Number(p))));
    setRead(keep);
    setDrafts(keep);
    setShown((n) => (n !== null && !held.current.includes(n) ? null : n));
  }, [heldKey, reachable]);
  /** Profiles whose left click would no longer click on the normal layer once saved. */
  const unclicking = [
    ...new Set(
      changes.filter((c) => !keypad && c.button === 1 && !c.hypershift && !clicks(c.action)).map((c) => c.profile),
    ),
  ];

  /** After a save of `p` that failed part way: the buttons it wrote already hold the draft on the
   * device, and become what the page compares the draft with. The others keep what was read, so
   * that a button changed in Synapse still stops the next save. */
  const reconcile = (p: number, draft: Layers | undefined) =>
    api.razerButtons(id, p).then(
      (status) => {
        const now = layersOf(status);
        setRead((all) => {
          const before = all[p];
          if (!before || !draft) return all;
          const next = Object.fromEntries(
            Object.entries(before).map(([b, layers]) => [
              b,
              layers.map((was, l) => {
                const wanted = draft[Number(b)]?.[l];
                const holds = now[Number(b)]?.[l];
                return wanted && holds && same(wanted, holds) ? holds : was;
              }),
            ]),
          ) as Layers;
          return { ...all, [p]: next };
        });
      },
      () => {},
    );
  const save = async () => {
    setBusy(true);
    setError(null);
    let saving: number | null = null;
    try {
      for (const p of [...new Set(changes.map((change) => change.profile))]) {
        saving = p;
        const mine = changes.filter((change) => change.profile === p).map(({ profile: _, ...change }) => change);
        take(await api.saveRazerButtons(id, p, mine), false);
      }
      onChanged();
    } catch (e) {
      setError(String(e));
      if (saving !== null) await reconcile(saving, drafts[saving]);
    } finally {
      setBusy(false);
    }
  };
  /** Drops the changes and reads the device again: after a button changed there since it was read,
   * the save refuses to overwrite it. */
  const cancel = () => {
    setDrafts({});
    setRead({});
    setError(null);
  };
  /** Creates or deletes a profile, then reads the device again. */
  const edit = <T,>(write: Promise<T>, then: (value: T) => void) => {
    setBusy(true);
    setError(null);
    write
      .then(then, (e) => setError(String(e)))
      .finally(() => {
        setBusy(false);
        onChanged();
      });
  };

  const header = (() => {
    if (profile === null) return null;
    const lead = <span className="ldot" style={{ "--c": color } as CSSProperties} />;
    if (renaming !== null) {
      return (
        <Rename
          lead={lead}
          value={renaming}
          onChange={setRenaming}
          onDone={() => {
            // The name a profile has without one is no name.
            const next = renaming.trim() === `Profil ${profile}` ? "" : renaming.trim();
            if (next !== (given(profile) ?? "")) onRename(profile, next);
            setRenaming(null);
          }}
        />
      );
    }
    // A keypad keeps its profiles: they are edited, not created or deleted. Over Bluetooth, a mouse
    // keeps its first profile.
    const free = !keypad && onboard && profiles.length < onboard.slots;
    const kept =
      profiles.length < 2
        ? "La souris garde un profil au moins."
        : device.bluetooth && profile === 1
          ? "En Bluetooth, la souris garde son premier profil."
          : undefined;
    return (
      <>
        <Switcher lead={lead} title={name(profile)}>
          {(close) => (
            <>
              <div className="mh">Profils {words.of}</div>
              {profiles.map((n) => (
                <button
                  key={n}
                  className={`opt ${n === profile ? "on" : ""}`}
                  onClick={() => {
                    setShown(n);
                    setSelected(null);
                    setPicker(false);
                    close();
                  }}
                >
                  <span className="nm">{name(n)}</span>
                  {n === onboard?.active && <span className="tag">actif</span>}
                  {changed(n) && <span className="tag">modifié</span>}
                  {n === profile && (
                    <span className="ck">
                      <Icon name="check" />
                    </span>
                  )}
                </button>
              ))}
              <div className="msep" />
              {free && (
                <button
                  className="opt"
                  disabled={busy || stale}
                  onClick={() => {
                    close();
                    edit(api.createDeviceProfile(id), setShown);
                  }}
                >
                  <Icon name="plus" className="mi" />
                  <span className="nm">Nouveau profil</span>
                </button>
              )}
              <button
                className="opt"
                onClick={() => {
                  close();
                  setRenaming(name(profile));
                }}
              >
                <span className="nm">Renommer « {name(profile)} »</span>
              </button>
              {!keypad && (
                <ConfirmItem
                  key={`${id}/${profile}`}
                  label={`Supprimer « ${name(profile)} »`}
                  confirm="Cliquer encore pour supprimer de la souris"
                  disabled={kept ?? (busy || stale ? "…" : undefined)}
                  onConfirm={() => {
                    close();
                    edit(api.deleteDeviceProfile(id, profile), () => {
                      setShown(null);
                      setSelected(null);
                      setRead(({ [profile]: _, ...rest }) => rest);
                      setDrafts(({ [profile]: _, ...rest }) => rest);
                    });
                  }}
                />
              )}
            </>
          )}
        </Switcher>
        <div className="seg hseg">
          {[false, true].map((on) => (
            <button
              key={String(on)}
              className={hypershift === on ? "on" : ""}
              onClick={() => {
                setHypershift(on);
                setPicker(false);
              }}
            >
              {on ? "Hypershift" : "Normal"}
            </button>
          ))}
        </div>
      </>
    );
  })();

  const layers = profile !== null ? drafts[profile] : undefined;
  if (profile === null || !layers) {
    const why = !reachable
      ? device.asleep
        ? "La souris ne répond pas : bouge-la pour la réveiller."
        : `Neuron n’a pas pu lire les profils ${words.of}.`
      : unread
        ? `Impossible de lire ${words.the} : ${unread}`
        : error;
    // A device asleep is read again by itself once it wakes; this tries at once, or after another failure.
    const retry = () => (reachable && profile !== null ? readProfile(profile) : onRefresh());
    return frame(
      header,
      <div className="deskwrap">
        {why ? (
          <div className="unread">
            <p className="hint warn">{why}</p>
            <button className="act-btn quiet" onClick={retry}>
              Réessayer
            </button>
          </div>
        ) : (
          reachable && <p className="hint">Lecture {words.of}…</p>
        )}
      </div>,
      info,
    );
  }

  const layer = hypershift ? 1 : 0;
  const layerName = hypershift ? "couche Hypershift" : "couche normale";
  const where = `${name(profile)}${hypershift ? " · Hypershift" : ""}`;
  const buttonOf = (input: string) => model.inputs.find((i) => i.id === input)?.button;
  const drawn = new Set((drawing?.caps ?? []).map((cap) => buttonOf(cap.id)));
  const extras = Object.keys(layers)
    .map(Number)
    .filter((b) => !drawn.has(b));
  const idOf = (b: number) => model.inputs.find((i) => i.button === b)?.id ?? "";
  /** The mouse's other side plates, drawn beside the one the drawing shows, each button in order. */
  const plates = [2, 6]
    .map((size) => ({ size, buttons: extras.filter((b) => idOf(b).startsWith(`plate${size}_`)) }))
    .filter((plate) => plate.buttons.length > 0);
  /** The button underneath the mouse, drawn below it, under the wheel. */
  const under = drawing ? extras.find((b) => idOf(b) === "profile_button") : undefined;
  const wheel = drawing?.caps.find((cap) => cap.id === "wheel_click");
  const underX = wheel ? wheel.x + wheel.w / 2 : (drawing?.w ?? 0) / 2;
  const others = extras.filter((b) => b !== under && !plates.some((plate) => plate.buttons.includes(b)));
  /** The name of a button on the device, shorter under a cap with `short`. */
  const buttonName = (b: number, short = false) => {
    const input = model.inputs.find((i) => i.button === b);
    const cap = input && drawing?.caps.find((c) => c.id === input.id);
    const undrawn = input && UNDRAWN[input.id];
    return cap?.label ?? undrawn?.[short ? 0 : 1] ?? `Bouton ${b.toString(16).padStart(2, "0")}`;
  };

  const state = (b: number): CapState => {
    const action = layers[b][layer];
    const st = !same(action, read[profile][b][layer])
      ? "def"
      : action.type === "disabled"
        ? "off"
        : action.type === "hypershift"
          ? "lyr"
          : "nat";
    return { st, label: actionText(action), c: color, action: asAction(action) };
  };
  /** Sets what the selected button does on the layer shown. Hypershift goes on both layers: held,
   * the button keeps the device on its Hypershift layer. */
  const set = (action: RazerAction) => {
    if (selected === null) return;
    const both = action.type === "hypershift";
    setDrafts({
      ...drafts,
      [profile]: {
        ...layers,
        [selected]: layers[selected].map((a, l) => (both || l === layer ? action : a)) as [RazerAction, RazerAction],
      },
    });
  };
  const select = (b: number) => {
    setSelected(b === selected ? null : b);
    setPicker(false);
  };

  const board = (
    <>
      <div className="deskwrap" ref={box}>
        <div className="desk" ref={desk}>
          <div className="dev">
            <div className="rzrow" style={{ paddingBottom: under !== undefined ? 84 : 0 }}>
              {plates.map(({ size, buttons }) => (
                <div key={size} className="rzplate">
                  <div className="plain" style={{ gridTemplateColumns: `repeat(${size > 2 ? 2 : 1}, 38px)` }}>
                    {buttons.map((b, i) => (
                      <CapButton
                        key={b}
                        cap={{ w: 38, h: 38, num: String(i + 1), label: buttonName(b) }}
                        state={state(b)}
                        selected={b === selected}
                        onSelect={() => select(b)}
                      />
                    ))}
                  </div>
                  <span className="rzcap">Panneau {size} boutons</span>
                </div>
              ))}
              {drawing && (
                <div className="board" style={{ width: drawing.w, height: drawing.h }}>
                  {drawing.body}
                  {drawing.caps.map((cap) => {
                    const b = buttonOf(cap.id);
                    if (b === undefined || !layers[b]) return null;
                    return (
                      <CapButton
                        key={cap.id}
                        cap={cap}
                        state={state(b)}
                        selected={b === selected}
                        onSelect={() => select(b)}
                        style={{ position: "absolute", left: cap.x, top: cap.y }}
                      />
                    );
                  })}
                  {under !== undefined && (
                    <div className="rzunder" style={{ left: underX - 24, top: drawing.h + 18 }}>
                      <CapButton
                        cap={{ w: 48, h: 40, label: buttonName(under) }}
                        state={state(under)}
                        selected={under === selected}
                        onSelect={() => select(under)}
                      />
                      <span className="rzcap">Dessous</span>
                    </div>
                  )}
                </div>
              )}
            </div>
            {others.length > 0 && (
              <>
                <div
                  className="plain"
                  style={{ gridTemplateColumns: `repeat(${Math.max(1, Math.min(4, others.length))}, 64px)` }}
                >
                  {others.map((b) => (
                    <div key={b} className="pin">
                      <CapButton
                        cap={{ w: 48, h: 44, label: buttonName(b) }}
                        state={state(b)}
                        selected={b === selected}
                        onSelect={() => select(b)}
                      />
                      <span>{buttonName(b, true)}</span>
                    </div>
                  ))}
                </div>
                <div className="devlab">
                  <span>Des boutons que le dessin ne montre pas.</span>
                </div>
              </>
            )}
          </div>
        </div>
      </div>
      {(count > 0 || error) && (
        <div className="kmbar">
          {count > 0 && (
            <>
              <span>{`${count} ${words.button}${count > 1 ? "s" : ""} modifié${keypad ? "e" : ""}${count > 1 ? "s" : ""}`}</span>
              <button className="act-btn quiet" disabled={busy} onClick={cancel}>
                Annuler
              </button>
              <button className="act-btn" disabled={busy || stale} onClick={save}>
                {busy ? "Écriture…" : `Enregistrer ${words.in}`}
              </button>
            </>
          )}
          {unclicking.length > 0 && (
            <p className="hint warn">
              Sur {unclicking.map(name).join(", ")}, le clic gauche ne cliquera plus, même sans Neuron.
            </p>
          )}
          {error && (
            <p className="hint warn">
              Impossible d’écrire {words.in} : {error}
            </p>
          )}
        </div>
      )}
    </>
  );

  if (selected === null || !layers[selected]) {
    const idle = (
      <>
        <div className="idle kmidle">
          <Icon name={deviceIcon(device)} />
          <p>
            {keypad ? "Clique une touche pour choisir ce qu’elle fait" : "Clique un bouton pour choisir ce qu’il fait"}{" "}
            sur <b>{where}</b>.
          </p>
          {hypershift && !Object.values(layers).some(([normal]) => normal.type === "hypershift") && (
            <p className="hint warn">
              {keypad
                ? "Aucune touche n’active Hypershift dans ce profil : donne ce rôle à une touche sur la couche normale."
                : "Aucun bouton n’active Hypershift dans ce profil : donne ce rôle à un bouton sur la couche normale."}
            </p>
          )}
        </div>
        {info}
      </>
    );
    return frame(header, board, idle);
  }

  const action = layers[selected][layer];
  const was = read[profile][selected][layer];
  const kind = kindOf(action);
  const keys = asAction(action);
  const main = action.type === "media" ? action.media : action.type === "key" ? action.key : null;
  const cap = state(selected);
  const media = action.type === "media" ? action.media : null;
  const label = cap.label || "—";
  // Held, a Hypershift button keeps the device on that layer: it is set on the normal one.
  const locked = hypershift && layers[selected][0].type === "hypershift";
  // The left click set to something else on the normal layer: the mouse no longer clicks, even
  // without Neuron, until it is set back.
  const unclicked = !keypad && selected === 1 && !clicks(layers[1]?.[0]);
  const pick = (next: Action | null) => {
    const picked = next?.type === "keys" ? fromKeys(next.keys) : next?.type === "media" ? next : null;
    if (picked) set(picked as RazerAction);
  };
  const choices = (table: [number, string, string][], value: number | null, make: (v: number) => RazerAction) => (
    <div className="seg">
      {table.map(([v, , words]) => (
        <button key={v} className={v === value ? "on" : ""} onClick={() => set(make(v))}>
          {words}
        </button>
      ))}
    </div>
  );

  let detail: ReactNode;
  if (main) {
    detail = (
      <>
        <div className="flabel">Modificateurs</div>
        <Modifiers action={keys} onToggle={(k) => pick(toggleModifier(keys, k))} />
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
  } else if (action.type === "mouse_button") {
    detail = (
      <div className="bgrid">
        {MOUSE.map(([button, short, words]) => (
          <button
            key={button}
            className={button === action.button ? "on" : ""}
            title={words}
            onClick={() => set({ type: "mouse_button", button })}
          >
            {short}
          </button>
        ))}
      </div>
    );
  } else if (action.type === "dpi" || action.type === "dpi_clutch") {
    detail = (
      <>
        <div className="seg">
          {DPI_STEPS.map(([step, , words]) => (
            <button
              key={step}
              className={action.type === "dpi" && action.step === step ? "on" : ""}
              onClick={() => set({ type: "dpi", step })}
            >
              {{ 1: "Suivant", 2: "Précédent", 6: "En boucle" }[step] ?? words}
            </button>
          ))}
          <button
            className={action.type === "dpi_clutch" ? "on" : ""}
            onClick={() => set({ type: "dpi_clutch", x: 400, y: 400 })}
          >
            Maintenu
          </button>
        </div>
        {action.type === "dpi_clutch" ? (
          <label className="dpirow">
            {(action.x === action.y ? (["both"] as const) : (["x", "y"] as const)).map((axis) => (
              <input
                key={axis}
                className="field"
                type="number"
                min={100}
                max={30000}
                step={50}
                title={axis === "both" ? undefined : axis.toUpperCase()}
                value={axis === "y" ? action.y : action.x}
                onChange={(e) => {
                  const dpi = Math.round(Number(e.target.value));
                  if (dpi < 100 || dpi > 30000) return;
                  set({
                    type: "dpi_clutch",
                    x: axis === "y" ? action.x : dpi,
                    y: axis === "x" ? action.y : dpi,
                  });
                }}
              />
            ))}
            <span>DPI tant que le bouton est maintenu</span>
          </label>
        ) : (
          <p className="hint">{actionWords(action)}.</p>
        )}
      </>
    );
  } else if (action.type === "profile") {
    detail = choices(PROFILE_STEPS, action.step, (step) => ({ type: "profile", step }));
  } else if (action.type === "hypershift") {
    detail = (
      <p className="hint flush">
        {keypad
          ? "Maintenue, cette touche fait passer le pavé sur sa couche Hypershift : les autres touches y font ce que cette couche leur donne."
          : "Maintenu, ce bouton fait passer la souris sur sa couche Hypershift : les autres boutons y font ce que cette couche leur donne."}
      </p>
    );
  } else if (action.type === "side_scroll" || action.type === "scroll_mode") {
    detail = (
      <>
        <div className="seg">
          <button className={action.type === "scroll_mode" ? "on" : ""} onClick={() => set({ type: "scroll_mode" })}>
            Mode molette
          </button>
          {SCROLLS.map(([direction]) => (
            <button
              key={direction}
              className={action.type === "side_scroll" && action.direction === direction ? "on" : ""}
              onClick={() => set({ type: "side_scroll", direction, interval: 0x14 })}
            >
              {direction === 0x68 ? "Gauche" : "Droite"}
            </button>
          ))}
        </div>
        <p className="hint">
          {action.type === "scroll_mode"
            ? "Fait passer la molette du défilement cranté au défilement libre, et inversement."
            : `${actionWords(action)}, répété tant que le bouton est maintenu.`}
        </p>
      </>
    );
  } else if (action.type === "disabled") {
    detail = (
      <p className="hint flush">
        {keypad ? "La touche" : "Le bouton"} ne fait rien sur {where}.
      </p>
    );
  } else {
    detail = (
      <p className="hint flush">
        Une fonction Razer que Neuron ne connaît pas, d’origine ou réglée avec Synapse : Neuron la garde telle quelle.
        Choisis autre chose pour la remplacer.
      </p>
    );
  }

  const inspector = (
    <>
      <div className="ey">{deviceName}</div>
      <div className="ih">{buttonName(selected)}</div>
      <div className="well" style={{ "--c": color } as CSSProperties}>
        <span
          className={`cap ${cap.st} ${!media && [...label].length > 3 ? "long" : ""}`}
          style={{ "--c": color } as CSSProperties}
        >
          {media ? <MediaIcon media={media} /> : <span className="lab">{label}</span>}
        </span>
        <small>
          sur <b>{where}</b>
          {!same(action, was) ? " · modifié" : ""}
        </small>
      </div>
      <div className="sh">
        {keypad ? "Touche" : "Bouton"} sur la {layerName}
      </div>
      <fieldset className="kmfields" disabled={busy || locked}>
        <div className="tiles three" style={{ "--c": color } as CSSProperties}>
          {TYPES.filter(([type]) => !keypad || KEYPAD_TYPES.includes(type)).map(([type, icon, typeName]) => (
            <button
              key={type}
              className={`tl ${kind === type ? "on" : ""}`}
              onClick={() => {
                if (kind === type) return;
                if (type === "key") setPicker(true);
                else if (type === "mouse_button") set({ type, button: 1 });
                else if (type === "dpi") set({ type, step: 1 });
                else if (type === "profile") set({ type, step: 4 });
                else if (type === "scroll") set({ type: "scroll_mode" });
                else if (type === "hypershift" || type === "disabled") set({ type });
              }}
            >
              <Icon name={icon} />
              {typeName}
            </button>
          ))}
        </div>
        <div className="dtl">
          {locked ? (
            <p className="hint flush">
              {keypad ? "Cette touche active Hypershift : change-la" : "Ce bouton active Hypershift : change-le"} sur la
              couche normale.
            </p>
          ) : (
            detail
          )}
        </div>
        {unclicked && (
          <p className="hint warn">
            Sans clic gauche, la souris ne clique plus, même sans Neuron : garde un autre moyen de cliquer pour revenir
            ici.
          </p>
        )}
        {!same(action, was) && (
          <button className="linkbtn" onClick={() => set(was)}>
            Rétablir « {actionWords(was)} »
          </button>
        )}
      </fieldset>
      <div className="sh">Sur les deux couches</div>
      <div className="tlx">
        {[true, false].map((on) => {
          const a = layers[selected][on ? 1 : 0];
          return (
            <div
              key={String(on)}
              className={`row pick ${on === hypershift ? "cur" : ""}`}
              style={{ "--c": layerColor(on ? 1 : 0) } as CSSProperties}
              onClick={() => setHypershift(on)}
            >
              <i />
              <span className="nm">{on ? "Hypershift" : "Normale"}</span>
              <span className="v">{actionWords(a)}</span>
            </div>
          );
        })}
      </div>
      {picker && (
        <KeyPicker
          action={keys}
          color={color}
          subtitle={`${deviceName} · ${buttonName(selected)} · ${where}`}
          onPick={(k) => {
            set(pickFor(action, k));
            setPicker(false);
          }}
          onToggleModifier={(k) => pick(toggleModifier(keys, k))}
          onClose={() => setPicker(false)}
        />
      )}
    </>
  );
  return frame(header, board, inspector);
}
