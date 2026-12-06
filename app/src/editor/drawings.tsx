/** How the editor draws each device: its body, and where each input sits. Inputs are those of the
 * device's model (`crates/neuron-devices/models`), by id. */

import type { ReactNode } from "react";
import type { DeviceModel } from "./profile";
import { keyLabel } from "./keys";

export type Cap = {
  id: string;
  /** Number printed in the corner, as on the device. */
  num?: string;
  /** Name in the app, in place of the model's English label. */
  label: string;
  x: number;
  y: number;
  w: number;
  h: number;
  /** Extra classes: shape (`r-pill`…), `wheel`, `surf` for a large surface. */
  cls?: string;
};

export type Drawing = { w: number; h: number; short: string; caps: Cap[]; body: ReactNode };

/** The device silhouettes: an outline pass with a shadow, then a fill pass, so overlapping parts
 * merge into one body. */
function Body({ shapes }: { shapes: (props: { className: string }) => ReactNode }) {
  return (
    <>
      <g filter="url(#fShadow)">{shapes({ className: "body-o" })}</g>
      {shapes({ className: "body-f" })}
    </>
  );
}

const NAGA_SHELL =
  "M235 4C274 4 300 30 300 96L300 252C300 318 274 348 235 348C196 348 170 318 170 252L170 96C170 30 196 4 235 4Z";

const naga: Drawing = {
  w: 312,
  h: 352,
  short: "Naga V3 Pro",
  caps: [
    ...Array.from({ length: 12 }, (_, i) => ({
      id: `side_${i + 1}`,
      num: String(i + 1),
      label: `Bouton latéral ${i + 1}`,
      x: 14 + (i % 3) * 44,
      y: 98 + Math.floor(i / 3) * 44,
      w: 38,
      h: 38,
    })),
    { id: "left_click", label: "Clic gauche", x: 176, y: 12, w: 55, h: 106, cls: "surf r-lc" },
    { id: "right_click", label: "Clic droit", x: 239, y: 12, w: 55, h: 106, cls: "surf r-rc" },
    { id: "wheel_up", label: "Molette vers le haut", x: 226, y: 34, w: 18, h: 24, cls: "wheel r-top" },
    { id: "wheel_click", label: "Clic molette", x: 226, y: 60, w: 18, h: 18, cls: "wheel r-mid" },
    { id: "wheel_down", label: "Molette vers le bas", x: 226, y: 80, w: 18, h: 24, cls: "wheel r-bot" },
    { id: "tilt_left", label: "Molette inclinée à gauche", x: 216, y: 54, w: 8, h: 30, cls: "r-mid" },
    { id: "tilt_right", label: "Molette inclinée à droite", x: 246, y: 54, w: 8, h: 30, cls: "r-mid" },
    { id: "below_wheel", label: "Bouton sous la molette", x: 216, y: 128, w: 38, h: 24, cls: "r-pill" },
    { id: "dpi_up", label: "DPI +", x: 224, y: 158, w: 22, h: 11, cls: "r-pill" },
    { id: "dpi_down", label: "DPI −", x: 224, y: 172, w: 22, h: 11, cls: "r-pill" },
    { id: "ring_click", label: "Clic annulaire", x: 292, y: 158, w: 20, h: 80, cls: "r-pill" },
  ],
  body: (
    <svg className="deco" width="312" height="352">
      <Body shapes={(p) => <rect {...p} x="0" y="84" width="152" height="200" rx="26" />} />
      <Body shapes={(p) => <path {...p} d={NAGA_SHELL} />} />
      <path d={NAGA_SHELL} fill="url(#gSheen)" />
      <path d="M235 12V118" stroke="rgba(0,0,0,.55)" strokeWidth="2" />
      <rect x="223" y="293" width="24" height="3" rx="1.5" style={{ fill: "var(--lc)" }} opacity=".85" />
      <text className="plate-cap" x="76" y="304">
        PANNEAU LATÉRAL
      </text>
    </svg>
  ),
};

/** Drawings by device id. */
export const DRAWINGS: Record<string, Drawing> = { "1532:00e8": naga };

/** Why Neuron cannot change what an input does, if it cannot. */
export function unsupported(signal: string | undefined): string | null {
  if (!signal)
    return "Neuron ne voit pas ce bouton : l’appareil le gère lui-même. Il garde son rôle d’origine sur tous les layers.";
  if (signal === "button:1")
    return "Neuron ne touche jamais au clic gauche, pour qu’aucun profil ne puisse te priver du bouton principal.";
  if (signal.startsWith("wheel:")) return "Neuron ne lit pas encore la molette : elle garde son rôle d’origine.";
  return null;
}

const BUTTONS: Record<string, [string, string, string]> = {
  "1": ["Clic G", "G", "Clic gauche"],
  "2": ["Clic D", "D", "Clic droit"],
  "3": ["Milieu", "●", "Clic milieu"],
  "4": ["Préc.", "4", "Précédent"],
  "5": ["Suiv.", "5", "Suivant"],
};

export function buttonName(button: number): string {
  return BUTTONS[String(button)]?.[2] ?? `Bouton ${button}`;
}

export function buttonLabel(button: number): string {
  return BUTTONS[String(button)]?.[0] ?? `B${button}`;
}

/** What an input sends without Neuron, as a cap shows it. */
export function signalLabel(signal: string | undefined, narrow = false): string {
  if (!signal) return "";
  const [kind, value] = signal.split(":");
  if (kind === "key") return keyLabel(value);
  if (kind === "button") return BUTTONS[value]?.[narrow ? 1 : 0] ?? value;
  if (kind === "wheel") return { up: "▲", down: "▼", left: "‹", right: "›" }[value] ?? "";
  return value ?? "";
}

/** The input's name: the drawing's, the model's, or one made from the signal it stands for. */
export function inputLabel(device: string, input: string, model: DeviceModel | undefined): string {
  const drawn = DRAWINGS[device]?.caps.find((c) => c.id === input);
  if (drawn) return drawn.label;
  const modeled = model?.inputs.find((i) => i.id === input);
  if (modeled) return modeled.label;
  const [kind, value] = input.split(":");
  if (kind === "key") return `Touche ${keyLabel(value)}`;
  if (kind === "button") return buttonName(Number(value));
  return input;
}

/** The signal behind an input: from the model, or the input itself on a device without one. */
export function signalOf(input: string, model: DeviceModel | undefined): string | undefined {
  const modeled = model?.inputs.find((i) => i.id === input);
  if (modeled) return modeled.signal;
  return input.includes(":") ? input : undefined;
}
