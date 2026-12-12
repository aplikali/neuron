/** Connected devices, as the editor names and shows them. */

import { createContext } from "react";
import type { DeviceStatus } from "../api";
import type { IconName } from "../icons";

/** The connection each unit Neuron has met was last seen on (`EditorState.units`), for a device
 * not connected now. */
export const UnitConnections = createContext<Record<string, string>>({});

/** The id profiles give a connected device: its unit, by its serial number, or its connection, its
 * USB vendor and product ids, when Neuron reads no serial number. */
export function deviceId(device: DeviceStatus): string {
  return device.id;
}

/** The connection `device` is reached by (`1532:00aa`), which its model and drawing go by: the one
 * it is connected by, else the one Neuron last met it on, else its id, for a device named by its
 * connection. */
export function connectionOf(
  device: string,
  status: DeviceStatus | undefined,
  units: Record<string, string> | undefined,
): string {
  return status?.connection ?? units?.[device] ?? device;
}

/** Whether `device` is named by its connection, giving no serial number Neuron reads: nothing tells
 * it from another device of its model in its place. */
export function namedByConnection(device: DeviceStatus): boolean {
  return device.id === device.connection;
}

/** Whether `device` is a Dygma Defy, wired or wireless, whose layers the device page edits. Other
 * Dygma keyboards lay out their positions otherwise. */
export function isDefy(device: DeviceStatus): boolean {
  return device.vendorId === 0x35ef && [0x10, 0x12].includes(device.productId);
}

export function deviceIcon(device: DeviceStatus | undefined): IconName {
  return device?.kind === "mouse" ? "mouse" : device?.kind === "keypad" ? "keypad" : "split";
}

/** `nameOf` for each of `devices`, where two of them share a name, as two identical mice, each with
 * the end of its serial number, as printed under it (`Basilisk V3 Pro · 0804`). */
export function namesApart(devices: string[], nameOf: (device: string) => string): (device: string) => string {
  const named = new Map<string, Set<string>>();
  for (const device of devices) {
    const name = nameOf(device);
    named.set(name, (named.get(name) ?? new Set()).add(device));
  }
  return (device) => {
    const name = nameOf(device);
    const serial = /^razer:(.+)$/.exec(device)?.[1];
    const twin = [...(named.get(name) ?? [])].some((other) => other !== device);
    return serial && twin ? `${name} · ${serial.slice(-4)}` : name;
  };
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
