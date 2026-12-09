/** Connected devices, as the editor names and shows them. */

import type { DeviceStatus } from "../api";
import type { IconName } from "../icons";

/** The id profiles give a connected device: its USB vendor and product ids. */
export function deviceId(device: DeviceStatus): string {
  const hex = (n: number) => n.toString(16).padStart(4, "0");
  return `${hex(device.vendorId)}:${hex(device.productId)}`;
}

/** Whether `device` is a Dygma Defy, wired or wireless, whose layers the device page edits. Other
 * Dygma keyboards lay out their positions otherwise. */
export function isDefy(device: DeviceStatus): boolean {
  return device.vendorId === 0x35ef && [0x10, 0x12].includes(device.productId);
}

export function deviceIcon(device: DeviceStatus | undefined): IconName {
  return device?.kind === "mouse" ? "mouse" : device?.kind === "keypad" ? "keypad" : "split";
}

/** A device's name without its maker, which the rail has no room for. */
export function shortName(name: string): string {
  const short = name.replace(/^(Razer|Dygma|Logitech|Corsair|SteelSeries)\s+/, "");
  // Some devices shout their name ("DEFY").
  return /^[A-Z]{4,}$/.test(short) ? short[0] + short.slice(1).toLowerCase() : short;
}

export function lowestBattery(device: DeviceStatus): number | null {
  const levels = [device.battery, device.batteryLeft, device.batteryRight].filter((l): l is number => l !== null);
  return levels.length ? Math.min(...levels) : null;
}
