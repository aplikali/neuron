import type { CSSProperties } from "react";
import { Icon } from "../icons";
import { layerColor, monogram } from "../shared";
import { buttonLabel, commandLabel, scrollLabel, signalLabel, unsupported, type Cap, type Drawing } from "./drawings";
import { MediaIcon, keyLabel } from "./keys";
import { profileNames, resolve, type Action, type Profile } from "./profile";

export type Selection = { device: string; input: string };

/** Short text for what an action does, as a cap shows it; shorter still on a `narrow` cap. */
export function actionLabel(action: Action, profile: Profile, narrow = false): string {
  switch (action.type) {
    case "keys":
      return action.keys.map(keyLabel).join("");
    case "media":
      return keyLabel(action.media);
    case "button":
      return buttonLabel(action.button);
    case "scroll":
      return scrollLabel(action.direction);
    case "device":
      return commandLabel(action.command, narrow);
    case "text":
      return [...action.text].length > 6 ? `${[...action.text].slice(0, 5).join("")}…` : action.text || "“”";
    case "script":
      return "JS";
    case "layer": {
      const name = profile.layers.find((l) => l.id === action.layer)?.name ?? "?";
      return narrow ? monogram(name) : name;
    }
    case "profile": {
      const name = profileNames.get(action.profile) ?? action.profile;
      return narrow ? monogram(name) : `⇄ ${name}`;
    }
    case "disabled":
      return "⊘";
  }
}

export type CapState = {
  /** `nat` native, `def` bound here, `inh` inherited, `off` does nothing, `lyr` changes layer,
   * `inv` out of Neuron's reach. `inh` comes on top of the others. */
  st: string;
  label: string;
  /** Color of the layer the action comes from. */
  c: string;
  /** Color of the layer a layer action engages. */
  t?: string;
  action?: Action;
  from?: number;
};

/** What an input looks like on `layer`. `role` is what it does where no layer binds it, when that is
 * more than its signal (`roleAction`). */
export function capState(
  profile: Profile,
  device: string,
  input: string,
  signal: string | undefined,
  layer: number,
  narrow = false,
  role?: Action,
): CapState {
  if (unsupported(signal)) return { st: "inv", label: signalLabel(signal, narrow), c: layerColor(layer) };
  const resolved = resolve(profile, device, input, layer);
  if (!resolved && role)
    return { st: "nat", label: actionLabel(role, profile, narrow), c: layerColor(layer), action: role };
  if (!resolved) return { st: "nat", label: signalLabel(signal, narrow), c: layerColor(layer) };
  const { action, from } = resolved;
  let st = action.type === "layer" ? "lyr" : action.type === "disabled" ? "off" : "def";
  if (from !== layer) st += " inh";
  const target = action.type === "layer" ? profile.layers.findIndex((l) => l.id === action.layer) : -1;
  return {
    st,
    label: actionLabel(action, profile, narrow),
    c: layerColor(from),
    t: target >= 0 ? layerColor(target) : undefined,
    action,
    from,
  };
}

function sizeClass(label: string, width: number): string {
  const n = [...label].length;
  if (width < 30) return n > 1 ? "narrow" : "";
  return n <= 2 ? "" : n <= 3 ? "m" : n <= 5 ? "sm" : "xs";
}

/** One input: a cap at its place on a drawing, or in a row of a device without one. */
export function CapButton({
  state,
  cap,
  selected,
  onSelect,
  style,
}: {
  state: CapState;
  cap: Pick<Cap, "w" | "h" | "cls" | "num" | "label">;
  selected: boolean;
  onSelect: () => void;
  style?: CSSProperties;
}) {
  const media = state.action?.type === "media" && cap.w >= 14;
  const label = cap.w < 14 || media ? "" : state.label;
  const layerIcon = state.st.startsWith("lyr") && cap.w >= 38 && !cap.cls?.includes("surf");
  const vars = { "--c": state.c, ...(state.t ? { "--t": state.t } : {}) } as CSSProperties;
  return (
    <button
      className={`cap ${state.st} ${cap.cls ?? ""} ${sizeClass(label, cap.w)} ${selected ? "sel" : ""}`}
      title={cap.label}
      style={{ ...style, width: cap.w, height: cap.h, ...vars }}
      onClick={onSelect}
    >
      {cap.num && cap.h >= 36 && <span className="n">{cap.num}</span>}
      {media && state.action?.type === "media" ? (
        <MediaIcon media={state.action.media} />
      ) : (
        <>
          {layerIcon && <Icon name="layers" className="li" />}
          <span className="lab">{label}</span>
        </>
      )}
    </button>
  );
}

/** A device drawn with its inputs. */
export function Board({
  device,
  drawing,
  profile,
  layer,
  signals,
  roles,
  selection,
  onSelect,
}: {
  device: string;
  drawing: Drawing;
  profile: Profile;
  layer: number;
  signals: (input: string) => string | undefined;
  /** What an input does where no layer binds it, when that is more than its signal. */
  roles: (input: string) => Action | undefined;
  selection: Selection | null;
  onSelect: (selection: Selection) => void;
}) {
  return (
    <div className="board" style={{ width: drawing.w, height: drawing.h }}>
      {drawing.body}
      {drawing.caps.map((cap, i) => (
        <CapButton
          // Two caps can stand for one input, on a keyboard where two keys send the same thing.
          key={i}
          cap={cap}
          state={capState(profile, device, cap.id, signals(cap.id), layer, cap.w < 30, roles(cap.id))}
          selected={selection?.device === device && selection.input === cap.id}
          onSelect={() => onSelect({ device, input: cap.id })}
          style={{
            position: "absolute",
            left: cap.x,
            top: cap.y,
            ...(cap.rot ? { transform: `rotate(${cap.rot}deg)` } : {}),
          }}
        />
      ))}
    </div>
  );
}
