/** Devices asleep, which the app reads again until they wake. */

import { useEffect } from "react";
import { api, type DeviceStatus } from "./api";

/** A change to make to the list of devices. */
type Update = (change: (all: DeviceStatus[]) => DeviceStatus[]) => void;

/** The devices being read alone. */
const reading = new Set<string>();

/** Reads the device `id` again, alone, unless a read of it runs already: its new status takes the
 * place of the old one, also under another id, as a receiver named by its connection whose mouse
 * woke and gave its serial number. A device the read did not find, or a read that failed, leaves
 * the list as it is: the next scan of every device drops a device gone. */
export function readDevice(id: string, update: Update): void {
  if (reading.has(id)) return;
  reading.add(id);
  api
    .devices(id)
    .then(
      ([found]) => {
        if (found) update((all) => all.map((device) => (device.id === id ? found : device)));
      },
      () => {},
    )
    .finally(() => reading.delete(id));
}

/** Reads each device asleep in `devices` again, alone, every few seconds while the window has
 * focus: woken, it shows at once, without the scan of every device a refresh would make. */
export function useWaking(devices: DeviceStatus[] | null, update: Update) {
  const key = (devices ?? [])
    .filter((device) => device.asleep)
    .map((device) => device.id)
    .join(" ");
  useEffect(() => {
    if (!key) return;
    const timer = window.setInterval(() => {
      if (document.hasFocus()) key.split(" ").forEach((id) => readDevice(id, update));
    }, 3000);
    return () => window.clearInterval(timer);
  }, [key, update]);
}
