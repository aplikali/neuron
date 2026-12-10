/** A device's profiles, or a keyboard's layers: the one in use, picked by hand, and what Neuron does
 * with them when routing starts (at launch or after a pause) and when it stops (at a pause or when
 * Neuron quits). */

import { useState } from "react";
import { api, type DeviceStatus, type Switching } from "../api";
import { Icon } from "../icons";
import { deviceId } from "./device";
import { useLayerName } from "./layerNames";
import { Switcher } from "./Switcher";

type Choice = Switching["start"] | Switching["stop"];

const DEFAULT: Switching = { start: "neuron", stop: "previous" };

function same(a: Choice, b: Choice): boolean {
  return typeof a === "string" || typeof b === "string" ? a === b : a.profile === b.profile;
}

/** A compact dropdown of `options`, on `value`. `onPick` also gets the option shown as picked:
 * what is shown can differ from what is saved. */
function Pick<T extends Choice>({
  value,
  options,
  onPick,
}: {
  value: T;
  options: [T, string][];
  onPick: (value: T) => void;
}) {
  const title = options.find(([option]) => same(option, value))?.[1] ?? "";
  return (
    <Switcher className="compact" lead={null} title={title}>
      {(close) =>
        options.map(([option, label], i) => (
          <button
            key={i}
            className={`opt ${same(option, value) ? "on" : ""}`}
            onClick={() => {
              onPick(option);
              close();
            }}
          >
            <span className="nm">{label}</span>
            {same(option, value) && (
              <span className="ck">
                <Icon name="check" />
              </span>
            )}
          </button>
        ))
      }
    </Switcher>
  );
}

/** The profile the device uses, or the layer a keyboard is on, as a row of the device's card: the
 * one picked there is put in use at once, and nothing is written to the device's memory. */
export function ActiveProfile({ device, onChanged }: { device: DeviceStatus; onChanged: () => void }) {
  const keyboard = device.kind === "keyboard";
  const { given, label: named } = useLayerName(deviceId(device), keyboard ? "Layer" : "Profil");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const onboard = device.onboard;
  if (!onboard) return null;
  const neuron = (n: number) => onboard.owned && n === onboard.slots;
  const label = (n: number) => (neuron(n) && !given(n) ? "Profil Neuron" : named(n));
  // Even the one shown: the device may have changed since it was read, or hold other layers on
  // under it.
  const pick = (n: number) => {
    if (busy) return;
    setBusy(true);
    setError(null);
    // Neuron's profile records the one it leaves, to go back to.
    (neuron(n) ? api.useDeviceProfile(deviceId(device)) : api.setDeviceProfile(deviceId(device), n))
      .catch((e) => setError(String(e)))
      .finally(() => {
        setBusy(false);
        onChanged();
      });
  };

  return (
    <>
      <div className="r choose">
        <span>{keyboard ? "Layer actif" : "Profil actif"}</span>
        <Pick
          value={{ profile: onboard.active }}
          options={onboard.profiles.map((n) => [{ profile: n }, label(n)])}
          onPick={({ profile }) => pick(profile)}
        />
      </div>
      {error && (
        <p className="hint warn">
          Impossible de changer {keyboard ? "de layer" : "de profil"} : {error}
        </p>
      )}
    </>
  );
}

export function DeviceSwitching({
  device,
  switching,
  onChange,
}: {
  device: DeviceStatus;
  switching: Switching | undefined;
  onChange: (switching: Switching) => void;
}) {
  const onboard = device.onboard;
  const keyboard = device.kind === "keyboard";
  const { label } = useLayerName(deviceId(device), keyboard ? "Layer" : "Profil");
  if (!onboard) return null;
  const word = keyboard ? "Layer" : "Profil";
  const neuron = onboard.owned && onboard.profiles.includes(onboard.slots) ? onboard.slots : null;
  const current = switching ?? DEFAULT;
  // Without Neuron's profile, "neuron" changes nothing.
  const start = current.start === "neuron" && neuron === null ? "keep" : current.start;
  /** The device's other profiles, and the one picked when the device no longer holds it. */
  const profiles = (picked: Choice): [{ profile: number }, string][] => {
    const held = onboard.profiles.filter((n) => n !== neuron);
    const numbers = typeof picked === "object" && !held.includes(picked.profile) ? [...held, picked.profile] : held;
    return numbers.sort((a, b) => a - b).map((n) => [{ profile: n }, label(n)]);
  };
  const starts: [Switching["start"], string][] = [
    ...(neuron !== null ? ([["neuron", `${word} Neuron`]] as [Switching["start"], string][]) : []),
    ["keep", "Ne rien changer"],
    ...profiles(start),
  ];
  const stops: [Switching["stop"], string][] = [
    ["previous", "Revenir à celui d’avant"],
    ["keep", "Ne rien changer"],
    ...profiles(current.stop),
  ];

  return (
    <div className="card setup switching">
      <div className="ctitle">Avec Neuron</div>
      <div className="rows">
        <div className="r">
          <span>Au démarrage</span>
          <Pick
            value={start}
            options={starts}
            onPick={(start) => same(start, current.start) || onChange({ ...current, start })}
          />
        </div>
        <div className="r">
          <span>À l’arrêt</span>
          <Pick
            value={current.stop}
            options={stops}
            onPick={(stop) => same(stop, current.stop) || onChange({ ...current, stop })}
          />
        </div>
      </div>
      <p className="hint">Neuron démarre à son lancement ou après une pause, et s’arrête en pause ou en quittant.</p>
    </div>
  );
}
