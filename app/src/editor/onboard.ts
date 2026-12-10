/** The buttons a device handles itself at the factory (the model's `onboard` ones): Neuron sees one
 * only where the profile the device uses makes it send its signal, which the device page sets. */

import type { DeviceStatus } from "../api";
import { buttonName, signalLabel, signalOf } from "./drawings";
import type { DeviceModel } from "./profile";

/** What a button does on the device by itself, as `Action::describe` names it. */
const ONBOARD: Record<string, string> = {
  scroll_left: "Défilement à gauche",
  scroll_right: "Défilement à droite",
  scroll: "Défilement horizontal",
  scroll_mode: "Mode de défilement",
  dpi_up: "DPI +",
  dpi_down: "DPI −",
  dpi: "DPI",
  dpi_clutch: "DPI maintenue",
  profile: "Changement de profil",
  disabled: "Rien",
  hypershift: "Hypershift",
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

/** Whether `input` does not send its signal in the profile the device uses: Neuron does not see it. */
export function awaitsSetup(input: string, status: DeviceStatus | undefined): boolean {
  return status?.onboard?.items.some((item) => item.input === input && !item.ready) ?? false;
}

/** Why Neuron does not see `input`, when `awaitsSetup`, and what the device would send instead
 * once the user makes Neuron see it (`api.revealInput`): none when its action could not be read. */
export function setupNote(
  input: string,
  status: DeviceStatus | undefined,
  model: DeviceModel | undefined,
): { note: string; sends?: string; seen?: [number, string] } | undefined {
  const item = status?.onboard?.items.find((item) => item.input === input && !item.ready);
  if (!item) return undefined;
  if (item.current === "unreadable")
    return { note: "Neuron n’a pas pu lire ce que fait ce bouton dans l’appareil : voir Appareils." };
  return {
    note: `Dans le profil que l’appareil utilise, ce bouton fait « ${onboardLabel(item.current)} » : Neuron ne le voit pas.`,
    sends: signalLabel(signalOf(input, model)),
    // The profile in use and what the button does there, as shown: a click writes only if they hold.
    seen: [status!.onboard!.active, item.current],
  };
}
