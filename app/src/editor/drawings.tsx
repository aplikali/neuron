/** How the editor draws each device: its body, and where each input sits. Inputs are those of the
 * device's model (`crates/neuron-devices/models`), by id, or on a keyboard configured on the device
 * (the Defy), the signal each key sends. */

import type { ReactNode } from "react";
import type { DeviceStatus, LayerMode } from "../api";
import type { Action, DeviceCommand, DeviceModel, Direction, DpiStep } from "./profile";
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
  /** Turn, in degrees, of a key set on an arc. */
  rot?: number;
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

/** A wheel that scrolls and clicks, top to bottom from `y`. */
function wheel(x: number, y: number, w: number, notch: number, click: number): Cap[] {
  return [
    { id: "wheel_up", label: "Molette vers le haut", x, y, w, h: notch, cls: "wheel r-top" },
    { id: "wheel_click", label: "Clic molette", x, y: y + notch + 2, w, h: click, cls: "wheel r-mid" },
    { id: "wheel_down", label: "Molette vers le bas", x, y: y + notch + click + 4, w, h: notch, cls: "wheel r-bot" },
  ];
}

/** Four directions around (`cx`, `cy`): a thumbpad or a stick. */
function cross(prefix: string, name: string, cx: number, cy: number, gap: number): Cap[] {
  const [l, s] = [22, 20];
  return [
    { id: `${prefix}_up`, label: `${name} vers le haut`, x: cx - l / 2, y: cy - gap - s, w: l, h: s, cls: "r-top" },
    { id: `${prefix}_down`, label: `${name} vers le bas`, x: cx - l / 2, y: cy + gap, w: l, h: s, cls: "r-bot" },
    {
      id: `${prefix}_left`,
      label: `${name} vers la gauche`,
      x: cx - gap - s,
      y: cy - l / 2,
      w: s,
      h: l,
      cls: "r-left",
    },
    { id: `${prefix}_right`, label: `${name} vers la droite`, x: cx + gap, y: cy - l / 2, w: s, h: l, cls: "r-right" },
  ];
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
    ...wheel(226, 34, 18, 24, 18),
    { id: "tilt_left", label: "Molette inclinée à gauche", x: 216, y: 54, w: 8, h: 30, cls: "r-mid" },
    { id: "tilt_right", label: "Molette inclinée à droite", x: 246, y: 54, w: 8, h: 30, cls: "r-mid" },
    { id: "below_wheel", label: "Bouton sous la molette", x: 216, y: 128, w: 38, h: 24, cls: "r-pill" },
    { id: "dpi", label: "Second bouton sous la molette", x: 224, y: 160, w: 22, h: 12, cls: "r-pill" },
    { id: "forward", label: "Suivant (bouton 5)", x: 180, y: 26, w: 14, h: 30, cls: "r-pill" },
    { id: "back", label: "Précédent (bouton 4)", x: 180, y: 60, w: 14, h: 30, cls: "r-pill" },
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

const BASILISK_SHELL =
  "M115 4C156 4 185 28 185 92L185 262C185 322 156 348 115 348C74 348 45 322 45 262L45 92C45 28 74 4 115 4Z";

const basilisk: Drawing = {
  w: 200,
  h: 352,
  short: "Basilisk V3 Pro",
  caps: [
    { id: "left_click", label: "Clic gauche", x: 51, y: 12, w: 59, h: 124, cls: "surf r-lc" },
    { id: "right_click", label: "Clic droit", x: 120, y: 12, w: 59, h: 124, cls: "surf r-rc" },
    ...wheel(106, 34, 18, 24, 18),
    { id: "tilt_left", label: "Molette inclinée à gauche", x: 96, y: 54, w: 8, h: 30, cls: "r-mid" },
    { id: "tilt_right", label: "Molette inclinée à droite", x: 126, y: 54, w: 8, h: 30, cls: "r-mid" },
    { id: "scroll_mode", label: "Mode de défilement", x: 104, y: 114, w: 22, h: 12, cls: "r-pill" },
    { id: "dpi_cycle", label: "Bouton DPI", x: 104, y: 132, w: 22, h: 12, cls: "r-pill" },
    { id: "trigger", label: "Gâchette multifonction", x: 16, y: 104, w: 18, h: 34, cls: "r-pill" },
    { id: "forward", label: "Suivant (bouton 5)", x: 16, y: 146, w: 18, h: 44, cls: "r-pill" },
    { id: "back", label: "Précédent (bouton 4)", x: 16, y: 196, w: 18, h: 44, cls: "r-pill" },
  ],
  body: (
    <svg className="deco" width="200" height="352">
      <Body
        shapes={(p) => (
          <>
            <path {...p} d={BASILISK_SHELL} />
            <path {...p} d="M62 92C34 104 10 136 10 190C10 246 30 290 64 312Z" />
          </>
        )}
      />
      <path d={BASILISK_SHELL} fill="url(#gSheen)" />
      <path d="M115 12V136" stroke="rgba(0,0,0,.55)" strokeWidth="2" />
      <rect x="103" y="293" width="24" height="3" rx="1.5" style={{ fill: "var(--lc)" }} opacity=".85" />
    </svg>
  ),
};

/** The 20-key Tartarus layout (Tartarus V2, Tartarus Pro): four rows of five keys on a slight arc,
 * the wheel in place of a 20th key, and the thumb module on the right. */
const TARTARUS_ARC = [16, 6, 0, 0, 0];

const tartarusPro: Drawing = {
  w: 336,
  h: 352,
  short: "Tartarus Pro",
  caps: [
    ...Array.from({ length: 19 }, (_, i) => {
      const [row, col] = [Math.floor(i / 5), i % 5];
      const num = String(i + 1).padStart(2, "0");
      return {
        id: `key_${num}`,
        num,
        label: `Touche ${num}`,
        x: 16 + col * 46,
        y: 18 + row * 46 + TARTARUS_ARC[col],
        w: 40,
        h: 40,
      };
    }),
    ...wheel(208, 156, 24, 20, 14),
    { id: "thumb_key", label: "Touche du pouce", x: 262, y: 100, w: 22, h: 22, cls: "r-round" },
    ...cross("dpad", "Pavé directionnel", 292, 164, 10),
    { id: "key_20", num: "20", label: "Touche 20 · barre d’espace", x: 258, y: 226, w: 66, h: 38 },
  ],
  body: (
    <svg className="deco" width="336" height="352">
      <Body
        shapes={(p) => (
          <>
            <rect {...p} x="4" y="4" width="250" height="230" rx="24" />
            <rect {...p} x="20" y="196" width="204" height="152" rx="48" />
            <rect {...p} x="246" y="62" width="86" height="214" rx="30" />
          </>
        )}
      />
      <circle cx="292" cy="164" r="38" fill="#121316" stroke="rgba(255,255,255,.05)" />
      {[0, 1, 2].map((i) => (
        <circle key={i} cx={302 + i * 9} cy="84" r="2" fill="rgba(255,255,255,.14)" />
      ))}
    </svg>
  ),
};

/** Razer Tartarus V2 Pro: five rows of six keys with a wide first column (27 keys), a stick and
 * three buttons beside it, all numbered as on the product's own drawings. */
const V2_WIDE: Record<number, number> = { 23: 72, 27: 66 };

const tartarusV2Pro: Drawing = {
  w: 356,
  h: 352,
  short: "Tartarus V2 Pro",
  caps: [
    ...[6, 6, 6, 5, 4].flatMap((count, row) =>
      Array.from({ length: count }, (_, col) => {
        const n = [0, 6, 12, 18, 23][row] + col + 1;
        const x = col === 0 ? 16 : 80 + (col - 1) * 44;
        const w = col === 0 ? 58 : (V2_WIDE[n] ?? 38);
        return { id: `key_${n}`, num: String(n), label: `Touche ${n}`, x, y: 16 + row * 44, w, h: 38 };
      }),
    ),
    { id: "hypershift", label: "Bouton Hypershift", x: 234, y: 244, w: 26, h: 26, cls: "r-round" },
    { id: "keymap_cycle", label: "Changement de keymap", x: 232, y: 278, w: 20, h: 20, cls: "r-round" },
    { id: "profile_cycle", label: "Changement de profil", x: 240, y: 306, w: 20, h: 20, cls: "r-round" },
    ...cross("stick", "Stick", 302, 284, 12),
    { id: "stick_click", label: "Clic du stick", x: 292, y: 274, w: 20, h: 20, cls: "r-round" },
  ],
  body: (
    <svg className="deco" width="356" height="352">
      <Body
        shapes={(p) => (
          <>
            <rect {...p} x="4" y="4" width="302" height="242" rx="24" />
            <rect {...p} x="20" y="214" width="196" height="134" rx="46" />
            <rect {...p} x="222" y="222" width="130" height="122" rx="44" />
          </>
        )}
      />
      <circle cx="302" cy="284" r="40" fill="#121316" stroke="rgba(255,255,255,.05)" />
    </svg>
  ),
};

/** Drawings by device id, for devices with a model. */
export const DRAWINGS: Record<string, Drawing> = {
  "1532:00e8": naga,
  "1532:00ab": basilisk,
  "1532:0244": tartarusPro,
  "1532:02eb": tartarusV2Pro,
};

/** Dygma Defy, from its 5 × 16 key matrix (position = row × 16 + column), on a grid of 65 units
 * per key: each column's x and vertical offset on the left half, and the y of rows 0 to 3. The right
 * half mirrors it: column c pairs with column 15 − c. */
const DEFY_COLUMNS: [number, number, number][] = [
  [0, 105, 0],
  [1, 171, 0],
  [2, 236, -23],
  [3, 301, -40],
  [4, 366, -23],
  [5, 431, -23],
  [6, 497, 10],
];
const DEFY_ROWS = [111, 176, 241, 306];
/** The left thumb keys fan out on two arcs around one center, outer key first. */
const DEFY_FAN = { cx: 300, cy: 800, arcs: [[424, [64, 65, 66, 67]] as const, [362, [71, 70, 69, 68]] as const] };
const DEFY_SCALE = 0.6;
/** The drawing in units: the left half's leftmost edge, its top, and the middle between halves. */
const [DEFY_X0, DEFY_Y0, DEFY_MID] = [80, 46, 635];
const DEFY_W = (DEFY_MID - DEFY_X0) * 2 * DEFY_SCALE;

/** The Defy's keys are set on the keyboard: a cap is what its position sends, on Neuron's layer once
 * the keyboard holds it, else on the keyboard's default layer, where positions that send the same key
 * are one input. A key that sends a spare key in Neuron's layer is an input of the model, named after
 * its position, and drawn as the key it stands for (`roleOf`). */
function defy(keys: (string | null)[], model: DeviceModel | undefined): Drawing {
  const caps: Cap[] = [];
  /** A key of the left half at (`x`, `y`) in units, and its mirror on the right half. */
  const pair = (pos: number, x: number, y: number, w: number, h: number, rot = 0) => {
    const mirror = Math.floor(pos / 16) * 16 + 15 - (pos % 16);
    for (const [p, left] of [
      [pos, x],
      [mirror, 2 * DEFY_MID - x - w],
    ]) {
      const signal = keys[p];
      const input = model?.inputs.find((i) => i.signal === signal)?.id ?? signal;
      const role = input ? roleAction(input, model) : undefined;
      caps.push({
        id: input ?? `pos_${p}`,
        label: role
          ? roleName(role)
          : input && signal
            ? signalName(roleOf(input, model) ?? signal)
            : "Touche gérée par la Defy",
        x: (left - DEFY_X0) * DEFY_SCALE,
        y: (y - DEFY_Y0) * DEFY_SCALE,
        w: w * DEFY_SCALE,
        h: h * DEFY_SCALE,
        rot: p === pos ? rot : -rot,
      });
    }
  };
  DEFY_ROWS.forEach((y, row) =>
    DEFY_COLUMNS.forEach(([col, x, shift]) => {
      // The inner column stops after the third row.
      if (row < 3 || col < 6) pair(row * 16 + col, x, y + shift, 57, 57);
    }),
  );
  for (const [radius, positions] of DEFY_FAN.arcs) {
    positions.forEach((pos, i) => {
      const turn = 5.8 + i * 8.8;
      // The last key of the lower arc is twice as tall, toward the center.
      const [h, r] = pos === 68 ? [104, radius - 24] : [57, radius];
      const a = (turn * Math.PI) / 180;
      pair(pos, DEFY_FAN.cx + r * Math.sin(a) - 28.5, DEFY_FAN.cy - r * Math.cos(a) - h / 2, 57, h, turn);
    });
  }
  const half = (flip: boolean) => (
    <g
      transform={`${flip ? `translate(${DEFY_W} 0) scale(-1 1) ` : ""}scale(${DEFY_SCALE}) translate(${-DEFY_X0} ${-DEFY_Y0})`}
    >
      <Body
        shapes={(p) => (
          <>
            <rect {...p} x="84" y="50" width="494" height="336" rx="44" />
            <rect {...p} x="268" y="340" width="346" height="208" rx="64" transform="rotate(19 441 444)" />
          </>
        )}
      />
    </g>
  );
  return {
    w: DEFY_W,
    h: 330,
    short: "Defy",
    caps,
    body: (
      <svg className="deco" width={DEFY_W} height="330">
        {half(false)}
        {half(true)}
      </svg>
    ),
  };
}

let defyCache: { keys: string; model: DeviceModel | undefined; drawing: Drawing } | null = null;

/** How to draw `device`: from its model, or from what a Defy reports. */
export function drawingOf(
  device: string,
  status: DeviceStatus | undefined,
  model: DeviceModel | undefined,
): Drawing | undefined {
  if (DRAWINGS[device]) return DRAWINGS[device];
  if (!device.startsWith("35ef:") || status?.keys.length !== 80) return undefined;
  const keys = status.keys.join(",");
  if (defyCache?.keys !== keys || defyCache.model !== model)
    defyCache = { keys, model, drawing: defy(status.keys, model) };
  return defyCache.drawing;
}

/** Why Neuron cannot change what an input does, if it cannot. */
export function unsupported(signal: string | undefined): string | null {
  if (!signal)
    return "Neuron ne voit pas ce bouton : l’appareil le gère lui-même. Il garde son rôle d’origine sur tous les layers.";
  if (signal === "key:caps_lock")
    return "macOS gère Verr. maj avant toute app : Neuron ne peut pas changer cette touche.";
  if (signal.startsWith("stick:")) return "Neuron ne lit pas encore le stick : il garde son rôle d’origine.";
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

/** The ways to scroll: the arrow a cap shows, as the wheel's own caps, and the name. */
export const SCROLLS: [Direction, string, string][] = [
  ["up", "▲", "Défiler vers le haut"],
  ["down", "▼", "Défiler vers le bas"],
  ["left", "‹", "Défiler vers la gauche"],
  ["right", "›", "Défiler vers la droite"],
];

export function scrollLabel(direction: Direction): string {
  return SCROLLS.find(([d]) => d === direction)?.[1] ?? "";
}

export function scrollName(direction: Direction): string {
  return SCROLLS.find(([d]) => d === direction)?.[2] ?? "";
}

/** A DPI step as the editor shows it: on a cap, on a narrow cap, as a button, by name, and a hint. */
type DpiShown = { step: DpiStep; label: string; narrow: string; button: string; name: string; hint: string };

/** In the inspector's order. */
export const DPI_STEPS: DpiShown[] = [
  {
    step: "down",
    label: "DPI−",
    narrow: "−",
    button: "Baisser",
    name: "Palier DPI précédent",
    hint: "Revient au palier DPI précédent, sans descendre sous le premier.",
  },
  {
    step: "up",
    label: "DPI+",
    narrow: "+",
    button: "Monter",
    name: "Palier DPI suivant",
    hint: "Passe au palier DPI suivant, sans dépasser le dernier.",
  },
  {
    step: "cycle",
    label: "DPI↻",
    narrow: "↻",
    button: "En boucle",
    name: "Paliers DPI en boucle",
    hint: "Passe au palier DPI suivant, et revient au premier après le dernier.",
  },
];

export function dpiShown(step: DpiStep): DpiShown {
  return DPI_STEPS.find((shown) => shown.step === step) ?? DPI_STEPS[0];
}

/** The DPI a `dpi_hold` command holds the mouse at, as a cap shows it. */
export function dpiHoldLabel(dpi: number, narrow = false): string {
  return narrow ? "◎" : `◎${dpi}`;
}

/** The DPI a `dpi_hold` command may hold: what the Razer mice's sensors take. */
export const DPI_RANGE: [number, number] = [100, 30000];

/** The ways a keyboard's own layer is engaged (`layer` commands): by name, and a hint. */
export const KEYBOARD_MODES: [LayerMode, string, string][] = [
  ["hold", "Maintenir", "Le layer du clavier est actif tant que l’entrée est maintenue."],
  ["toggle", "Basculer", "Chaque appui active ou désactive le layer du clavier."],
  [
    "move_to",
    "Aller à",
    "Le clavier ne garde que ce layer, au-dessus du layer Neuron quand il l’utilise : ses touches transparentes restent celles de Neuron.",
  ],
];

/** What a `device` command does, in words. */
export function commandName(command: DeviceCommand): string {
  switch (command.type) {
    case "dpi":
      return dpiShown(command.step).name;
    case "dpi_hold":
      return `${command.dpi} DPI maintenus`;
    case "profile":
      return `Profil ${command.profile}`;
    case "layer":
      return `Layer ${command.layer} · ${KEYBOARD_MODES.find(([m]) => m === command.mode)?.[1] ?? command.mode}`;
  }
}

/** A `device` command as a cap shows it; shorter still on a `narrow` cap. */
export function commandLabel(command: DeviceCommand, narrow = false): string {
  switch (command.type) {
    case "dpi":
      return dpiShown(command.step)[narrow ? "narrow" : "label"];
    case "dpi_hold":
      return dpiHoldLabel(command.dpi, narrow);
    case "profile":
      return `P${command.profile}`;
    case "layer":
      return `L${command.layer}`;
  }
}

/** What an input sends without Neuron, as a cap shows it. */
export function signalLabel(signal: string | undefined, narrow = false): string {
  if (!signal) return "";
  const [kind, value] = signal.split(":");
  if (kind === "key") return keyLabel(value);
  if (kind === "button") return BUTTONS[value]?.[narrow ? 1 : 0] ?? value;
  if (kind === "wheel") return { up: "▲", down: "▼", left: "‹", right: "›" }[value] ?? "";
  if (kind === "stick") return { up: "↑", down: "↓", left: "←", right: "→" }[value] ?? "";
  return value ?? "";
}

/** What an input does without Neuron, in words where a cap's symbol would not say it. The way a
 * notch scrolls depends on natural scrolling, so only its axis is named. */
export function signalRole(signal: string | undefined, short = false): string {
  const [kind, value] = signal?.split(":") ?? [];
  if (kind !== "wheel") return signalLabel(signal);
  if (short) return "défilement";
  return value === "left" || value === "right" ? "défilement horizontal" : "défilement vertical";
}

/** The name of an input that stands for the signal it sends. */
function signalName(input: string): string {
  const [kind, value] = input.split(":");
  if (kind === "key") return `Touche ${keyLabel(value)}`;
  if (kind === "button") return buttonName(Number(value));
  return input;
}

/** The input's name: the drawing's, the model's, or one made from the signal it stands for. */
export function inputLabel(input: string, model: DeviceModel | undefined, drawing: Drawing | undefined): string {
  const drawn = drawing?.caps.find((c) => c.id === input);
  if (drawn) return drawn.label;
  const modeled = model?.inputs.find((i) => i.id === input);
  if (modeled) return modeled.label;
  return signalName(input);
}

/** What an input stands for, as the editor shows it: the key it replaces when its own signal only
 * tells it apart from another one (`role`, the Defy's keys in Neuron's layer), else its signal. */
export function roleOf(input: string, model: DeviceModel | undefined): string | undefined {
  const role = model?.inputs.find((i) => i.id === input)?.role;
  return role?.type === "keys" && role.keys.length === 1 ? `key:${role.keys[0]}` : signalOf(input, model);
}

/** What an input does where no layer binds it, when that is more than a key (`roleOf`): a key with
 * modifiers, or one of the keyboard's layers. */
export function roleAction(input: string, model: DeviceModel | undefined): Action | undefined {
  const role = model?.inputs.find((i) => i.id === input)?.role;
  return role && !(role.type === "keys" && role.keys.length === 1) ? role : undefined;
}

/** A role (`roleAction`) in words. */
export function roleName(role: Action): string {
  if (role.type === "keys") return `Touche ${role.keys.map(keyLabel).join("")}`;
  if (role.type === "device") return commandName(role.command);
  return role.type;
}

/** The signal behind an input: from the model, or the input itself on a device without one. */
export function signalOf(input: string, model: DeviceModel | undefined): string | undefined {
  const modeled = model?.inputs.find((i) => i.id === input);
  if (modeled) return modeled.signal;
  return input.includes(":") ? input : undefined;
}
