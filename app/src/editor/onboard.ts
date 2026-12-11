/** The buttons of a device that keeps its own settings: Neuron tells one by what it sends in the
 * profile the device uses (`OnboardStatus.items`), and does not see one that does something itself
 * there, or sends what another one sends, until it sends a signal of its own. */

import type { DeviceStatus, RazerAction } from "../api";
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

/** The button of `input`, when Neuron does not see it in the profile the device uses, or could not
 * read it there. */
function unseen(input: string, status: DeviceStatus | undefined) {
  return status?.onboard?.items.find((item) => item.input === input && (!item.action || !item.signal));
}

/** Whether Neuron does not see `input` in the profile the device uses. */
export function awaitsSetup(input: string, status: DeviceStatus | undefined): boolean {
  return unseen(input, status) !== undefined;
}

/** `model` as the device is set: each button it read sends what it sends in the profile in use. A
 * button Neuron does not see keeps the model's signal, so that it can still be given an action. */
export function modelAsSet(model: DeviceModel | undefined, status: DeviceStatus | undefined) {
  const items = status?.onboard?.items;
  if (!model || !items?.length) return model;
  const signals = new Map(items.filter((item) => item.action && item.signal).map((item) => [item.input, item.signal!]));
  return {
    ...model,
    inputs: model.inputs.map((input) => ({ ...input, signal: signals.get(input.id) ?? input.signal })),
  };
}

/** Why Neuron does not see `input`, when `awaitsSetup`, and what the device would send instead
 * once the user makes Neuron see it (`api.revealInput`): none when Neuron cannot set it so, or its
 * action could not be read. The left click is set in the device page, which warns first. */
export function setupNote(
  input: string,
  status: DeviceStatus | undefined,
  model: DeviceModel | undefined,
  drawing: Drawing | undefined,
): { note: string; sends?: string; seen?: [number, RazerAction] } | undefined {
  const item = unseen(input, status);
  if (!item) return undefined;
  if (!item.action) return { note: "Neuron n’a pas pu lire ce que fait ce bouton dans l’appareil : voir Appareils." };
  const does = onboardLabel(item.current);
  const why = item.shares
    ? `Dans le profil que l’appareil utilise, ce bouton envoie « ${does} », comme « ${inputLabel(item.shares, model, drawing)} » : Neuron ne peut pas les distinguer.`
    : `Dans le profil que l’appareil utilise, ce bouton fait « ${does} » : Neuron ne le voit pas.`;
  if (!item.revealable)
    return { note: signalOf(input, model) === "button:1" ? `${why} Le clic gauche se règle dans Appareils.` : why };
  return {
    note: why,
    sends: signalLabel(signalOf(input, model)),
    // The profile in use and the button's action there, as read: a click writes only if they hold.
    seen: [status!.onboard!.active, item.action],
  };
}
