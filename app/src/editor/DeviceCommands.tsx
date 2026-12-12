/** The `device` action: a command for a device, any of them, not only the one the input belongs to.
 * A Razer mouse takes DPI steps, a held DPI and its profiles, only its profiles over Bluetooth; a
 * Dygma keyboard takes its layers and its macros. */

import { useContext, useEffect, useState } from "react";
import { api, type DeviceStatus, type KeymapKey } from "../api";
import { UnitConnections, connectionOf, deviceId } from "./device";
import { DPI_RANGE, DPI_STEPS, KEYBOARD_MODES, dpiShown } from "./drawings";
import { Caps } from "./keymapKeys";
import { LayerChips } from "./layerNames";
import type { Action, DeviceCommand } from "./profile";

type DeviceAction = Extract<Action, { type: "device" }>;

/** What Neuron can ask of a device: the profiles a mouse holds and whether it takes DPI commands,
 * or how many layers a keyboard has. */
type Commands = { kind: "mouse"; profiles: number[]; dpi: boolean } | { kind: "keyboard"; layers: number };

const RAZER = 0x1532;
/** Razer's vendor id over Bluetooth, where a `device` action only switches a mouse's profile. */
const RAZER_BLUETOOTH = 0x068e;
const DYGMA = 0x35ef;

/** The commands `device` takes, from what it reports while connected, else from its id. */
export function commandsOf(device: string, status: DeviceStatus | undefined): Commands | null {
  const vendor = status?.vendorId ?? parseInt(device.split(":")[0], 16);
  if (vendor === DYGMA) return { kind: "keyboard", layers: status?.onboard?.slots ?? 10 };
  if ((vendor === RAZER || vendor === RAZER_BLUETOOTH) && status?.kind === "mouse")
    return { kind: "mouse", profiles: status.onboard?.profiles ?? numbers(5), dpi: vendor === RAZER };
  return null;
}

/** `command` for a device that takes `commands`: as it is when the device can carry it out, else the
 * closest one it can (another profile it holds), else a first command. */
function fit(command: DeviceCommand, commands: Commands, held: boolean): DeviceCommand {
  if (commands.kind === "keyboard")
    return (command.type === "layer" && command.layer <= commands.layers) || command.type === "macro"
      ? command
      : firstCommand(commands, held);
  if (command.type === "layer" || command.type === "macro") return firstCommand(commands, held);
  if (command.type !== "profile" && !commands.dpi) return firstCommand(commands, held);
  if (command.type !== "profile" || commands.profiles.includes(command.profile)) return command;
  return commands.profiles.length ? { type: "profile", profile: commands.profiles[0] } : firstCommand(commands, held);
}

/** A first command for a device: a DPI cycle, like a mouse's own DPI button, or its first profile
 * when it takes no DPI command, or the keyboard's second layer, held when the input can be held. */
function firstCommand(commands: Commands, held: boolean): DeviceCommand {
  if (commands.kind === "keyboard") return { type: "layer", layer: 2, mode: held ? "hold" : "toggle" };
  return commands.dpi ? { type: "dpi", step: "cycle" } : { type: "profile", profile: commands.profiles[0] ?? 1 };
}

/** A new `device` action: for the input's own device when it takes commands, else for the first
 * connected device that does. `null` when none does. */
export function newDeviceAction(own: string | undefined, devices: DeviceStatus[], held: boolean): Action | null {
  const statusOf = (id: string) => devices.find((d) => deviceId(d) === id);
  for (const id of [...(own ? [own] : []), ...devices.map(deviceId)]) {
    const commands = commandsOf(id, statusOf(id));
    if (commands) return { type: "device", device: id, command: firstCommand(commands, held) };
  }
  return null;
}

/** `action` for a trigger that cannot hold anything (a release, a double tap): a command that lasts
 * while held becomes one that does not. */
export function unheld(action: Action): Action {
  if (action.type !== "device") return action;
  const { command } = action;
  if (command.type === "layer" && command.mode === "hold")
    return { ...action, command: { ...command, mode: "toggle" } };
  if (command.type === "dpi_hold") return { ...action, command: { type: "dpi", step: "cycle" } };
  return action;
}

function numbers(count: number): number[] {
  return Array.from({ length: count }, (_, i) => i + 1);
}

/** Picks the device a `device` action commands, and the command. */
export function DeviceChoice({
  action,
  devices,
  held,
  deviceName,
  onChange,
}: {
  action: DeviceAction;
  /** The connected devices. */
  devices: DeviceStatus[];
  /** The trigger is held: offer the commands that last while it is (a held layer or DPI). */
  held: boolean;
  deviceName: (id: string) => string;
  /** `typing` saves a little later. */
  onChange: (action: Action, typing?: boolean) => void;
}) {
  const units = useContext(UnitConnections);
  const statusOf = (id: string) => devices.find((d) => deviceId(d) === id);
  const status = statusOf(action.device);
  // A device that is not connected keeps the commands of its kind, and a mouse last met over
  // Bluetooth no DPI.
  const commands: Commands =
    commandsOf(action.device, status) ??
    (action.command.type === "layer" || action.command.type === "macro"
      ? { kind: "keyboard", layers: 10 }
      : {
          kind: "mouse",
          profiles: numbers(5),
          dpi: !connectionOf(action.device, status, units).startsWith("068e:"),
        });
  // What the keyboard's macros type, read from it while it is connected, and again after each scan:
  // they may have changed in Bazecor while the window was in the background.
  const [read, setRead] = useState<{ device: string; macros?: KeymapKey[][]; error?: string } | null>(null);
  const keyboard = commands.kind === "keyboard" ? status : undefined;
  useEffect(() => {
    if (!keyboard) return;
    const device = action.device;
    let live = true;
    api.keyboardMacros(device).then(
      (macros) => live && setRead({ device, macros }),
      (e) => live && setRead({ device, error: String(e) }),
    );
    return () => {
      live = false;
    };
  }, [action.device, keyboard]);
  const shown = keyboard && read?.device === action.device ? read : null;
  const macros = shown?.macros ?? null;
  const offered = [...new Set([...devices.map(deviceId).filter((id) => commandsOf(id, statusOf(id))), action.device])];
  const { command } = action;
  const set = (command: DeviceCommand, typing = false) => onChange({ ...action, command }, typing);
  const pick = (id: string) => {
    const next = commandsOf(id, statusOf(id));
    if (id === action.device || !next) return;
    onChange({ type: "device", device: id, command: fit(command, next, held) });
  };
  // The macros the keyboard holds, and the one chosen when it no longer holds it.
  const count = macros?.length ?? 0;
  const macroNumbers = [
    ...numbers(count),
    ...(command.type === "macro" && command.number > count ? [command.number] : []),
  ];
  // The profiles the mouse holds, and the one chosen when the mouse no longer holds it.
  const profiles =
    commands.kind === "mouse"
      ? [...new Set([...commands.profiles, ...(command.type === "profile" ? [command.profile] : [])])].sort(
          (a, b) => a - b,
        )
      : [];

  return (
    <>
      <div className="lchips">
        {offered.map((id) => (
          <button
            key={id}
            className={`lch ${id === action.device ? "on" : ""}`}
            style={{ "--c": "var(--acc)" } as React.CSSProperties}
            onClick={() => pick(id)}
          >
            {deviceName(id)}
          </button>
        ))}
      </div>
      {commands.kind === "mouse" ? (
        <>
          {commands.dpi && (
            <>
              <div className="flabel">Palier DPI</div>
              <div className="bgrid">
                {DPI_STEPS.map(({ step, button, name }) => (
                  <button
                    key={step}
                    title={name}
                    className={command.type === "dpi" && command.step === step ? "on" : ""}
                    onClick={() => set({ type: "dpi", step })}
                  >
                    {button}
                  </button>
                ))}
              </div>
              {(held || command.type === "dpi_hold") && (
                <>
                  <div className="flabel scroll">DPI maintenue</div>
                  <div className="bgrid dpihold">
                    <button
                      className={command.type === "dpi_hold" ? "on" : ""}
                      onClick={() => command.type !== "dpi_hold" && set({ type: "dpi_hold", dpi: 400 })}
                    >
                      Précision
                    </button>
                    {command.type === "dpi_hold" && (
                      <DpiField dpi={command.dpi} onChange={(dpi) => set({ type: "dpi_hold", dpi }, true)} />
                    )}
                  </div>
                </>
              )}
            </>
          )}
          <div className="flabel scroll">Profil</div>
          <div className="bgrid five">
            {profiles.map((n) => (
              <button
                key={n}
                title={commands.profiles.includes(n) ? undefined : "Absent de la souris"}
                className={command.type === "profile" && command.profile === n ? "on" : ""}
                onClick={() => set({ type: "profile", profile: n })}
              >
                {n}
              </button>
            ))}
          </div>
          <p className="hint">
            {command.type === "dpi"
              ? `${dpiShown(command.step).hint} Les paliers sont ceux du profil que la souris utilise.`
              : command.type === "dpi_hold"
                ? "Tant que l’entrée est maintenue, la souris passe à cette DPI, puis revient à celle d’avant au relâchement."
                : commands.dpi
                  ? "Met ce profil de la souris en service, comme son bouton de profil."
                  : "Met ce profil de la souris en service, comme son bouton de profil. En Bluetooth, cette action change le profil de la souris, pas ses DPI."}
          </p>
        </>
      ) : (
        <>
          <div className="flabel">Layer du clavier</div>
          <LayerChips
            device={action.device}
            count={commands.layers}
            value={command.type === "layer" ? command.layer : null}
            onPick={(n) =>
              set(
                command.type === "layer"
                  ? { ...command, layer: n }
                  : { type: "layer", layer: n, mode: held ? "hold" : "toggle" },
              )
            }
          />
          {command.type === "layer" && (
            <>
              <div className="seg modes">
                {KEYBOARD_MODES.filter(([m]) => held || m !== "hold" || command.mode === "hold").map(([m, name]) => (
                  <button
                    key={m}
                    className={command.mode === m ? "on" : ""}
                    onClick={() => set({ ...command, mode: m })}
                  >
                    {name}
                  </button>
                ))}
              </div>
              <p className="hint">{KEYBOARD_MODES.find(([m]) => m === command.mode)?.[2]}</p>
            </>
          )}
          {macroNumbers.length > 0 && (
            <>
              <div className="flabel scroll">Macro du clavier</div>
              <div className="bgrid five">
                {macroNumbers.map((n) => (
                  <button
                    key={n}
                    title={macros && n > count ? "Absente du clavier" : undefined}
                    className={command.type === "macro" && command.number === n ? "on" : ""}
                    onClick={() => set({ type: "macro", number: n })}
                  >
                    {n}
                  </button>
                ))}
              </div>
            </>
          )}
          {shown?.error && <p className="hint warn">Impossible de lire les macros du clavier : {shown.error}</p>}
          {command.type === "macro" &&
            (macros && !macros[command.number - 1] ? (
              <p className="hint warn">Le clavier n’a pas de macro {command.number} : la commande ne fait rien.</p>
            ) : (
              <>
                {macros?.[command.number - 1]?.length ? (
                  <div className="rows kmstored">
                    <div className="r">
                      <span>Tape</span>
                      <Caps keys={macros[command.number - 1]} />
                    </div>
                  </div>
                ) : null}
                <p className="hint">Le clavier joue cette macro à chaque appui, comme une touche qui la porte.</p>
              </>
            ))}
        </>
      )}
      {!status && <p className="hint">Non connecté : la commande ne fait rien tant que l’appareil n’est pas là.</p>}
    </>
  );
}

/** The DPI of a `dpi_hold` command. What is typed is kept while it is not a DPI the field takes yet
 * ("4" on the way to "400"). */
function DpiField({ dpi, onChange }: { dpi: number; onChange: (dpi: number) => void }) {
  const [text, setText] = useState(String(dpi));
  // Another action shown in the same place, such as another shortcut's: its DPI.
  useEffect(() => setText((typed) => (Number(typed) === dpi ? typed : String(dpi))), [dpi]);
  const [min, max] = DPI_RANGE;
  return (
    <label className="dpival">
      <input
        className="field"
        type="number"
        min={min}
        max={max}
        step={50}
        value={text}
        onChange={(e) => {
          setText(e.target.value);
          // Within the bounds, by steps of 50.
          if (e.target.value && e.target.validity.valid) onChange(Number(e.target.value));
        }}
        onBlur={() => setText(String(dpi))}
      />
      DPI
    </label>
  );
}
