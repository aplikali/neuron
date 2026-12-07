/** The buttons a device's neutral configuration sets on the device itself, and the write that sets
 * them, only when the user clicks. */

import { useState } from "react";
import { api, type DeviceStatus } from "../api";
import { Icon } from "../icons";
import { deviceId } from "./device";
import { buttonName, inputLabel, signalLabel, signalOf, type Drawing } from "./drawings";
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

function onboardLabel(current: string): string {
  const [kind, value] = current.split(":");
  if (kind === "button") return buttonName(Number(value));
  if (kind === "key") return signalLabel(current);
  return ONBOARD[current] ?? current;
}

/** Whether `input` waits for its device to be prepared: until then it sends nothing Neuron sees. */
export function awaitsSetup(input: string, status: DeviceStatus | undefined): boolean {
  return status?.setup.some((item) => item.input === input && !item.ready) ?? false;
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
  const [asking, setAsking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  if (device.setup.length === 0 && !device.restorable) return null;
  const pending = device.setup.some((item) => !item.ready);

  const run = (write: (id: string) => Promise<void>) => {
    setBusy(true);
    setError(null);
    write(deviceId(device))
      .catch((e) => setError(String(e)))
      .finally(() => {
        setBusy(false);
        setAsking(false);
        onDone();
      });
  };

  return (
    <div className="card setup">
      <div className="ctitle">Préparation pour Neuron</div>
      <div className="rows">
        {device.setup.map((item) => (
          <div key={item.input} className="r">
            <span>{inputLabel(item.input, model, drawing)}</span>
            {item.ready ? (
              <b className="ok">
                {onboardLabel(item.current)}
                <Icon name="check" />
              </b>
            ) : (
              <b className="todo">
                <span>{onboardLabel(item.current)}</span> → {signalLabel(signalOf(item.input, model))}
              </b>
            )}
          </div>
        ))}
      </div>
      {pending ? (
        <>
          <p className="hint">
            Pour que Neuron voie ces boutons, l’appareil doit leur faire envoyer une touche. Neuron l’écrit dans sa
            mémoire et garde leurs fonctions d’origine pour pouvoir les rétablir.
          </p>
          <button className="act-btn" disabled={busy} onClick={() => run(api.prepareDevice)}>
            {busy ? "Écriture…" : "Préparer pour Neuron"}
          </button>
        </>
      ) : (
        device.setup.length > 0 && <p className="hint">Prêt : Neuron voit tous ces boutons.</p>
      )}
      {device.restorable && (
        <button
          className={`delbtn ${asking ? "ask" : ""}`}
          disabled={busy}
          onBlur={() => setAsking(false)}
          onClick={() => (asking ? run(api.restoreDevice) : setAsking(true))}
        >
          {asking ? "Cliquer encore pour rétablir" : "Rétablir les fonctions d’origine"}
        </button>
      )}
      {error && <p className="hint warn">Impossible d’écrire dans l’appareil : {error}</p>}
    </div>
  );
}
