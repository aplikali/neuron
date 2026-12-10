/** Keys as Neuron names them (`neuron_core::Key`, by HID position), with the labels and names the
 * editor shows. Labels follow a US layout for now; the macOS input source comes later. */

import type { ReactNode } from "react";

const SPEAKER = <path d="M2.8 7.8h2.9l4-3.3v11l-4-3.3H2.8z" fill="currentColor" stroke="none" />;
const RAYS = [
  [10, 4.4],
  [10, 15.6],
  [4.4, 10],
  [15.6, 10],
  [13.96, 6.04],
  [6.04, 6.04],
  [6.04, 13.96],
  [13.96, 13.96],
];

/** Media keys (`neuron_core::MediaKey`): name, search words, icon. */
export const MEDIA: Record<string, [string, string, ReactNode]> = {
  previous_track: [
    "Piste précédente",
    "prev previous precedent",
    <>
      <path d="M4.5 5.5v9" />
      <path d="M16 5.2v9.6L7.5 10z" fill="currentColor" stroke="none" />
    </>,
  ],
  next_track: [
    "Piste suivante",
    "next suivant",
    <>
      <path d="M15.5 5.5v9" />
      <path d="M4 5.2v9.6l8.5-4.8z" fill="currentColor" stroke="none" />
    </>,
  ],
  play_pause: [
    "Lecture / pause",
    "play pause lecture",
    <>
      <path d="M3 5.2v9.6l7-4.8z" fill="currentColor" stroke="none" />
      <path d="M13.5 5.5v9M16.8 5.5v9" />
    </>,
  ],
  mute: [
    "Muet",
    "mute silence couper son",
    <>
      {SPEAKER}
      <path d="m13.4 7.8 4.4 4.4M17.8 7.8l-4.4 4.4" />
    </>,
  ],
  volume_down: [
    "Volume −",
    "volume son baisser moins down",
    <>
      {SPEAKER}
      <path d="M13.2 7.6a3.4 3.4 0 0 1 0 4.8" />
    </>,
  ],
  volume_up: [
    "Volume +",
    "volume son monter plus up",
    <>
      {SPEAKER}
      <path d="M13.2 7.6a3.4 3.4 0 0 1 0 4.8M15.6 5.2a6.8 6.8 0 0 1 0 9.6" />
    </>,
  ],
  brightness_down: [
    "Luminosité −",
    "luminosite ecran baisser moins brightness",
    <>
      <circle cx="10" cy="10" r="2.7" />
      {RAYS.map(([x, y]) => (
        <circle key={`${x},${y}`} cx={x} cy={y} r=".95" fill="currentColor" stroke="none" />
      ))}
    </>,
  ],
  brightness_up: [
    "Luminosité +",
    "luminosite ecran monter plus brightness",
    <>
      <circle cx="10" cy="10" r="3.1" />
      <path d="M10 4.8V2.6M10 15.2v2.2M4.8 10H2.6M15.2 10h2.2M13.68 6.32l1.55-1.55M6.32 6.32 4.77 4.77M6.32 13.68l-1.55 1.55M13.68 13.68l1.55 1.55" />
    </>,
  ],
};

export function MediaIcon({ media }: { media: string }) {
  return (
    <svg className="ic mi" viewBox="0 0 20 20">
      {MEDIA[media]?.[2]}
    </svg>
  );
}

const SYMBOLS: Record<string, string> = {
  escape: "esc",
  tab: "⇥",
  caps_lock: "⇪",
  left_shift: "⇧",
  right_shift: "⇧",
  left_control: "⌃",
  right_control: "⌃",
  left_alt: "⌥",
  right_alt: "⌥",
  left_gui: "⌘",
  right_gui: "⌘",
  space: "␣",
  enter: "↩",
  backspace: "⌫",
  delete: "⌦",
  up: "↑",
  down: "↓",
  left: "←",
  right: "→",
  home: "↖",
  end: "↘",
  page_up: "⇞",
  page_down: "⇟",
  insert: "Ins",
  print_screen: "Impr",
  scroll_lock: "Défil",
  pause: "Pause",
  num_lock: "⌧",
  grave: "`",
  minus: "-",
  equal: "=",
  left_bracket: "[",
  right_bracket: "]",
  backslash: "\\",
  semicolon: ";",
  quote: "'",
  comma: ",",
  period: ".",
  slash: "/",
  intl_backslash: "§",
  ...Object.fromEntries(numpad().map(([key, label]) => [key, label])),
};

/** The numeric keypad's keys, with their cap label and name, as Windows and Synapse name them: four
 * characters fit a cap. */
function numpad(): [string, string, string][] {
  const keys: [string, string, string][] = Array.from({ length: 10 }, (_, d) => [`num_${d}`, String(d), String(d)]);
  keys.push(["num_period", ".", "."], ["num_plus", "+", "+"], ["num_minus", "-", "-"], ["num_asterisk", "*", "*"]);
  keys.push(["num_slash", "/", "/"], ["num_equal", "=", "="], ["num_enter", "↩", "Entrée"]);
  return keys.map(([key, cap, name]) => [key, `Num${cap}`, `Num ${name}`]);
}

const NAMES: Record<string, string> = {
  escape: "Échap",
  tab: "Tabulation",
  caps_lock: "Verr. maj",
  left_shift: "Maj",
  right_shift: "Maj droite",
  left_control: "Contrôle",
  right_control: "Contrôle droite",
  left_alt: "Option",
  right_alt: "Option droite",
  left_gui: "Commande",
  right_gui: "Commande droite",
  space: "Espace",
  enter: "Entrée",
  backspace: "Effacer",
  delete: "Suppr.",
  up: "Flèche haut",
  down: "Flèche bas",
  left: "Flèche gauche",
  right: "Flèche droite",
  home: "Début",
  end: "Fin",
  page_up: "Page précédente",
  page_down: "Page suivante",
  insert: "Insertion",
  print_screen: "Impression écran",
  scroll_lock: "Arrêt défilement",
  pause: "Pause",
  num_lock: "Verr. num",
  grave: "Accent grave",
  minus: "Tiret",
  equal: "Égal",
  left_bracket: "Crochet ouvrant",
  right_bracket: "Crochet fermant",
  backslash: "Barre oblique inversée",
  semicolon: "Point-virgule",
  quote: "Apostrophe",
  comma: "Virgule",
  period: "Point",
  slash: "Barre oblique",
  intl_backslash: "Touche ISO",
  ...Object.fromEntries(numpad().map(([key, , name]) => [key, name])),
};

/** Short label for a key cap. */
export function keyLabel(key: string): string {
  if (SYMBOLS[key]) return SYMBOLS[key];
  if (MEDIA[key]) return MEDIA[key][0];
  return /^(f\d+|[a-z0-9])$/.test(key) ? key.toUpperCase() : key;
}

/** Full name of a key. */
export function keyName(key: string): string {
  if (NAMES[key]) return NAMES[key];
  if (MEDIA[key]) return MEDIA[key][0];
  if (/^f\d+$/.test(key)) return `Fonction ${key.toUpperCase()}`;
  if (/^\d$/.test(key)) return `Chiffre ${key}`;
  if (/^[a-z]$/.test(key)) return `Lettre ${key.toUpperCase()}`;
  return key;
}

export type Category = { id: string; name: string; wide?: boolean; keys: string[] };

/** Every key the picker offers, by category: those macOS can post (it has no key code for F21 to
 * F24, print screen, scroll lock or pause). */
export const CATEGORIES: Category[] = [
  { id: "letters", name: "Lettres", keys: "q w e r t y u i o p a s d f g h j k l z x c v b n m".split(" ") },
  { id: "digits", name: "Chiffres", keys: "1 2 3 4 5 6 7 8 9 0".split(" ") },
  {
    id: "symbols",
    name: "Symboles",
    keys: ["grave", "minus", "equal", "left_bracket", "right_bracket", "backslash", "semicolon", "quote"].concat([
      "comma",
      "period",
      "slash",
      "intl_backslash",
    ]),
  },
  { id: "fn", name: "Fonctions", keys: Array.from({ length: 20 }, (_, i) => `f${i + 1}`) },
  { id: "numpad", name: "Pavé numérique", wide: true, keys: numpad().map(([key]) => key) },
  {
    id: "edit",
    name: "Édition",
    wide: true,
    keys: ["escape", "tab", "space", "enter", "backspace", "delete", "insert", "caps_lock", "num_lock"],
  },
  {
    id: "nav",
    name: "Navigation",
    wide: true,
    keys: ["up", "down", "left", "right", "home", "end", "page_up", "page_down"],
  },
  {
    id: "mods",
    name: "Modificateurs",
    wide: true,
    keys: [
      "left_control",
      "right_control",
      "left_alt",
      "right_alt",
      "left_shift",
      "right_shift",
      "left_gui",
      "right_gui",
    ],
  },
  { id: "media", name: "Multimédia", wide: true, keys: Object.keys(MEDIA) },
];

const ALIASES: Record<string, string> = {
  enter: "return retour",
  escape: "esc",
  backspace: "delete",
  delete: "suppr del forward",
  space: "barre",
  page_up: "pgup",
  page_down: "pgdn",
  left_gui: "cmd command",
  right_gui: "cmd command",
  left_alt: "alt option",
  right_alt: "alt altgr option",
  left_control: "ctrl control",
  right_control: "ctrl control",
  left_shift: "shift",
  right_shift: "shift",
  print_screen: "prtsc print",
  caps_lock: "caps",
  num_lock: "numlock clear",
  ...Object.fromEntries(numpad().map(([key]) => [key, "pave numerique keypad numpad"])),
};

/** Lowercase, without accents, for search. */
export function fold(text: string): string {
  return text.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();
}

/** What a search matches a key against. */
export function haystack(key: string): string {
  return fold(
    [key.replace(/_/g, " "), keyLabel(key), keyName(key), ALIASES[key] ?? "", MEDIA[key]?.[1] ?? ""].join(" "),
  );
}

/** Modifier toggles, in the order a combination lists them. */
export const MODIFIERS: [string, string, string][] = [
  ["left_control", "⌃", "Ctrl"],
  ["left_alt", "⌥", "Option"],
  ["left_shift", "⇧", "Maj"],
  ["left_gui", "⌘", "Cmd"],
];
const MODIFIER_ORDER = MODIFIERS.map(([key]) => key);

export function isModifier(key: string): boolean {
  return /^(left|right)_(control|shift|alt|gui)$/.test(key);
}

/** Keys of a combination: modifiers first, in the usual order, each once. */
export function sortKeys(keys: string[]): string[] {
  const rank = (k: string) => (MODIFIER_ORDER.includes(k) ? MODIFIER_ORDER.indexOf(k) : 9);
  return [...new Set(keys)].sort((a, b) => rank(a) - rank(b));
}

/** The key that is not a modifier in a combination, or its last key. */
export function mainKey(keys: string[]): string | null {
  return [...keys].reverse().find((k) => !isModifier(k)) ?? null;
}

const CODES: Record<string, string> = {
  Escape: "escape",
  Tab: "tab",
  CapsLock: "caps_lock",
  ShiftLeft: "left_shift",
  ShiftRight: "right_shift",
  ControlLeft: "left_control",
  ControlRight: "right_control",
  AltLeft: "left_alt",
  AltRight: "right_alt",
  MetaLeft: "left_gui",
  MetaRight: "right_gui",
  Space: "space",
  Enter: "enter",
  Backspace: "backspace",
  Delete: "delete",
  Insert: "insert",
  ArrowUp: "up",
  ArrowDown: "down",
  ArrowLeft: "left",
  ArrowRight: "right",
  Home: "home",
  End: "end",
  PageUp: "page_up",
  PageDown: "page_down",
  Minus: "minus",
  Equal: "equal",
  BracketLeft: "left_bracket",
  BracketRight: "right_bracket",
  Backslash: "backslash",
  Semicolon: "semicolon",
  Quote: "quote",
  Comma: "comma",
  Period: "period",
  Slash: "slash",
  Backquote: "grave",
  IntlBackslash: "intl_backslash",
  NumLock: "num_lock",
  ...Object.fromEntries(Array.from({ length: 10 }, (_, d) => [`Numpad${d}`, `num_${d}`])),
  NumpadDecimal: "num_period",
  NumpadAdd: "num_plus",
  NumpadSubtract: "num_minus",
  NumpadMultiply: "num_asterisk",
  NumpadDivide: "num_slash",
  NumpadEqual: "num_equal",
  NumpadEnter: "num_enter",
};

/** The key at a `KeyboardEvent.code`: the physical position, which is what Neuron stores. */
export function keyOfCode(code: string): string | null {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3).toLowerCase();
  if (/^Digit\d$/.test(code)) return code.slice(5);
  if (/^F\d+$/.test(code) && Number(code.slice(1)) <= 20) return code.toLowerCase();
  return CODES[code] ?? null;
}
