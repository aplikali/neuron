/** Neuron's profile in the memory of a device whose model sets buttons on the device itself, or its
 * layer on a keyboard (the Defy): the buttons or keys it sets, and the writes that create it or
 * switch to it, only when the user clicks. */

import { useState } from "react";
import { api, type DeviceStatus } from "../api";
import { Icon } from "../icons";
import { deviceId } from "./device";
import { buttonName, inputLabel, signalLabel, signalOf, type Drawing } from "./drawings";
import { keyName } from "./keys";
import type { DeviceModel } from "./profile";

/** What a button does on the device by itself, as `Action::describe` names it. */
const ONBOARD: Record<string, string> = {
  scroll_left: "Défilement à gauche",
  scroll_right: "Défilement à droite",
  scroll: "Défilement horizontal",
  scroll_mode: "Mode de défilement",
  dpi_up: "DPI +",
  dpi_down: "DPI −",
  profile: "Profil suivant",
  disabled: "Rien",
  firmware: "Fonction de la souris",
  keyboard: "Fonction du clavier",
  transparent: "Transparente",
  mute: "Muet",
  play_pause: "Lecture/Pause",
  volume_up: "Volume +",
  volume_down: "Volume −",
  next_track: "Piste suivante",
  previous_track: "Piste précédente",
  media: "Touche média",
  combination: "Combinaison",
  unknown: "Autre fonction",
  unreadable: "Illisible",
};

/** A keyboard key's role or code in words: one Shift key looks like another. */
function keyboardLabel(code: string): string {
  return code.startsWith("key:") ? keyName(code.slice(4)) : onboardLabel(code);
}

function onboardLabel(current: string): string {
  const [kind, value] = current.split(":");
  if (kind === "layer_shift") return `Layer Shift ${value}`;
  if (kind === "layer_lock") return `Layer Lock ${value}`;
  if (kind === "layer_move") return `Layer Move ${value}`;
  if (kind === "button") return buttonName(Number(value));
  if (kind === "key") return signalLabel(current);
  return ONBOARD[current] ?? current;
}

/** Whether `input` does not send its key in the profile the device uses: it comes with Neuron's
 * profile. */
export function awaitsSetup(input: string, status: DeviceStatus | undefined): boolean {
  return status?.onboard?.items.some((item) => item.input === input && !item.ready) ?? false;
}

/** Why `input` cannot be set yet, when `awaitsSetup`. */
export function setupNote(input: string, status: DeviceStatus | undefined): string | undefined {
  const item = status?.onboard?.items.find((item) => item.input === input && !item.ready);
  if (!item) return undefined;
  if (item.current === "unreadable")
    return "Neuron n’a pas pu lire ce que fait ce bouton dans l’appareil : voir Appareils.";
  if (status?.kind === "keyboard")
    return (
      `Dans le layer que le clavier utilise, cette touche fait « ${onboardLabel(item.current)} ». ` +
      "Neuron la distingue des autres avec le layer Neuron : voir Appareils."
    );
  return (
    `Dans le profil que l’appareil utilise, ce bouton fait « ${onboardLabel(item.current)} ». ` +
    "Il envoie sa touche à Neuron avec le profil Neuron : voir Appareils."
  );
}

export function DeviceSetup({
  device,
  model,
  drawing,
  onDone,
}: {
  device: DeviceStatus;
  model: DeviceModel | undefined;
  drawing: Drawing | undefined;
  /** A write ended: read the device again. */
  onDone: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [asking, setAsking] = useState<"replace" | "remove" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const onboard = device.onboard;
  if (!onboard) return null;
  const id = deviceId(device);
  const held = onboard.profiles.includes(onboard.slots);
  const mine = held && onboard.owned;
  const inUse = mine && onboard.active === onboard.slots;
  const pending = onboard.items.some((item) => !item.ready);
  // A keyboard keeps Neuron's layer among its own layers; a mouse, its profile among its profiles.
  const keyboard = device.kind === "keyboard";
  const what = keyboard ? "layer" : "profil";
  const slot = keyboard ? `le layer ${onboard.slots}` : `l’emplacement ${onboard.slots}`;

  const run = (write: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    write()
      .catch((e) => setError(String(e)))
      .finally(() => {
        setBusy(false);
        setAsking(null);
        onDone();
      });
  };
  /** A first click asks, a second one acts. */
  const confirm = (what: "replace" | "remove", write: () => Promise<void>) =>
    asking === what ? run(write) : setAsking(what);

  let hint: string;
  let action: { label: string; onClick: () => void } | null = null;
  if (!mine) {
    hint = keyboard
      ? `Neuron écrit son propre layer dans ${slot} du clavier : chaque touche y envoie un code à elle, et Neuron ` +
        "les distingue toutes. Chacune garde son rôle tant que tu ne lui donnes pas d’action. Tes autres layers ne " +
        "changent pas, et Neuron remet celui que tu utilisais quand il quitte."
      : `Neuron crée son propre profil dans ${slot} de l’appareil : chaque bouton ci-dessus y envoie une touche que ` +
        "Neuron voit. Tes autres profils ne changent pas, et Neuron remet celui que tu utilisais quand il quitte.";
    action = held
      ? {
          label: asking === "replace" ? "Cliquer encore pour remplacer" : `Créer le ${what} Neuron`,
          onClick: () => confirm("replace", () => api.prepareDevice(id, true)),
        }
      : { label: `Créer le ${what} Neuron`, onClick: () => run(() => api.prepareDevice(id, false)) };
  } else if (!inUse) {
    hint = `L’appareil utilise le ${what} ${onboard.active}. Neuron repasse sur le sien à son prochain lancement.`;
    action = { label: `Utiliser le ${what} Neuron`, onClick: () => run(() => api.useDeviceProfile(id)) };
  } else if (pending) {
    hint = keyboard
      ? "Le layer Neuron ne suit plus le layer par défaut du clavier, qui a changé depuis."
      : "Des boutons du profil Neuron n’envoient pas encore leur touche.";
    action = { label: `Mettre à jour le ${what} Neuron`, onClick: () => run(() => api.prepareDevice(id, false)) };
  } else {
    hint = `L’appareil utilise le ${what} Neuron (${slot}) tant que Neuron tourne.`;
  }

  return (
    <div className="card setup">
      <div className="ctitle">Mémoire de l’appareil</div>
      <div className="rows">
        {onboard.items.map((item) =>
          item.role && item.sends ? (
            // A keyboard key Neuron's layer tells apart: what it stands for, and the key it sends there.
            <div key={item.input} className="r">
              <span>{keyboardLabel(item.role)}</span>
              {item.ready ? (
                <b className="ok">
                  {keyboardLabel(item.sends)}
                  <Icon name="check" />
                </b>
              ) : (
                <b className="todo">
                  {item.current !== item.role && <span>{keyboardLabel(item.current)}</span>} →{" "}
                  {keyboardLabel(item.sends)}
                </b>
              )}
            </div>
          ) : (
            <div key={item.input} className="r">
              <span>{inputLabel(item.input, model, drawing)}</span>
              {item.ready ? (
                <b className="ok">
                  {signalLabel(signalOf(item.input, model))}
                  <Icon name="check" />
                </b>
              ) : (
                <b className="todo">
                  <span>{onboardLabel(item.current)}</span> → {signalLabel(signalOf(item.input, model))}
                </b>
              )}
            </div>
          ),
        )}
      </div>
      <p className="hint">{hint}</p>
      {held && !mine && (
        <p className="hint warn">
          {keyboard
            ? `Le layer ${onboard.slots} contient déjà des touches : elles seront remplacées.`
            : `L’emplacement ${onboard.slots} contient déjà un profil : il sera remplacé.`}
        </p>
      )}
      {action && (
        <button className="act-btn" disabled={busy} onBlur={() => setAsking(null)} onClick={action.onClick}>
          {busy ? "Écriture…" : action.label}
        </button>
      )}
      {mine && (
        <button
          className={`delbtn ${asking === "remove" ? "ask" : ""}`}
          disabled={busy}
          onBlur={() => setAsking(null)}
          onClick={() => confirm("remove", () => api.removeDeviceProfile(id))}
        >
          {asking === "remove" ? "Cliquer encore pour supprimer" : `Supprimer le ${what} Neuron`}
        </button>
      )}
      {error && <p className="hint warn">Impossible d’écrire dans l’appareil : {error}</p>}
    </div>
  );
}
