/** Every device, as a window shows them. */

import { api, type DeviceStatus } from "./api";

/** A loader of every device for a window, which `show` receives, with whether the window read them
 * itself (`fresh`). Reading them all takes seconds, a few hundred milliseconds per device: until
 * the window has a read of its own, it gets at once what Neuron last read of them. A load asked
 * while a read runs does not queue another one behind it each time: one more read follows, which
 * sees what changed meanwhile. */
export function deviceLoader(show: (devices: DeviceStatus[], fresh: boolean) => void): () => void {
  let read = false;
  let running = false;
  let again = false;
  const scan = () => {
    running = true;
    api
      .devices()
      .then(
        (devices) => {
          read = true;
          show(devices, true);
        },
        () => {},
      )
      .finally(() => {
        running = false;
        if (again) {
          again = false;
          scan();
        }
      });
  };
  return () => {
    if (!read) {
      // None before Neuron's first read ends: the window still says it is reading them.
      api.knownDevices().then(
        (known) => !read && known.length > 0 && show(known, false),
        () => {},
      );
    }
    if (running) again = true;
    else scan();
  };
}
