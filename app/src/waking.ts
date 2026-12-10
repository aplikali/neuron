/** Devices asleep, which the app reads again until they wake. */

import { useEffect } from "react";
import { api, type DeviceStatus } from "./api";

/** Reads each device asleep in `devices` again, alone, every few seconds while the window has
 * focus: woken, it shows at once, without the scan of every device a refresh would make. `update`
 * gets the change to make to the list. */
export function useWaking(
  devices: DeviceStatus[] | null,
  update: (change: (all: DeviceStatus[]) => DeviceStatus[]) => void,
) {
  const asleep = (devices ?? []).filter((device) => device.asleep).map((device) => device.id);
  const key = asleep.join(" ");
  useEffect(() => {
    if (!key) return;
    let reading = false;
    const timer = window.setInterval(() => {
      if (reading || !document.hasFocus()) return;
      reading = true;
      const reads = key.split(" ").map((id) =>
        api.devices(id).then(
          ([found]) =>
            update((all) =>
              found ? all.map((device) => (device.id === id ? found : device)) : all.filter((d) => d.id !== id),
            ),
          () => {},
        ),
      );
      Promise.all(reads).finally(() => (reading = false));
    }, 3000);
    return () => window.clearInterval(timer);
  }, [key, update]);
}
