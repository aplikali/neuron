/** The names given to a keyboard's own layers. The keyboard keeps none, so Neuron keeps them, by
 * device id and layer number from 1. */

import { createContext, useContext } from "react";
import { layerColor } from "../shared";

export const LayerNames = createContext<Record<string, Record<string, string>>>({});

/** The name given to layer `n` (from 1) of `device`, if any. */
export function givenName(
  names: Record<string, Record<string, string>>,
  device: string,
  n: number,
): string | undefined {
  return names[device]?.[n] || undefined;
}

/** `device`'s layers by name: the name given to layer `n` (from 1), else `Layer n`; `label` keeps
 * the number with a given name, for a list where two layers may share one. */
export function useLayerName(device: string) {
  const names = useContext(LayerNames);
  const given = (n: number) => givenName(names, device, n);
  return {
    given,
    name: (n: number) => given(n) ?? `Layer ${n}`,
    label: (n: number) => (given(n) ? `${n} · ${given(n)}` : `Layer ${n}`),
  };
}

/** Picks one of a keyboard's `count` layers: each by its number, as the keyboard and its software
 * count them, and its name. */
export function LayerChips({
  device,
  count,
  value,
  onPick,
}: {
  device: string;
  count: number;
  /** The layer picked, from 1. */
  value: number | null;
  onPick: (n: number) => void;
}) {
  const { given } = useLayerName(device);
  return (
    <div className="lchips">
      {Array.from({ length: count }, (_, i) => i + 1).map((n) => (
        <button
          key={n}
          className={`lch ${n === value ? "on" : ""}`}
          style={{ "--c": layerColor(n - 1) } as React.CSSProperties}
          onClick={() => onPick(n)}
        >
          <i />
          {given(n) ? `${n} · ${given(n)}` : n}
        </button>
      ))}
    </div>
  );
}
