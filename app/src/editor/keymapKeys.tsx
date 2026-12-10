/** The keys of a Dygma keyboard's keymap (`KeymapKey`), as caps and words show them. */

import type { KeymapKey } from "../api";
import { KEYBOARD_MODES } from "./drawings";
import { keyLabel, keyName } from "./keys";

const SPECIAL: Record<string, [string, string]> = {
  dual_use: ["2×", "Touche double"],
  one_shot: ["1×", "Touche à un coup"],
  led: ["LED", "Effet lumineux"],
  other: ["•", "Touche spéciale"],
};

/** A key as a cap shows it. */
export function keyText(key: KeymapKey): string {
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

/** A key in words; a layer by `layerName` (from 1), if given. */
export function keyWords(key: KeymapKey, layerName?: (n: number) => string): string {
  switch (key.type) {
    case "keys":
      return key.keys.map(keyName).join(" + ");
    case "layer":
      return `${layerName?.(key.layer) ?? `Layer ${key.layer}`} · ${KEYBOARD_MODES.find(([m]) => m === key.mode)?.[1] ?? key.mode}`;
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
export function Caps({ keys }: { keys: KeymapKey[] }) {
  return (
    <span className="kmcaps">
      {keys.map((key, i) => (
        <kbd key={i}>{keyText(key)}</kbd>
      ))}
    </span>
  );
}
