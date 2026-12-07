/** Recording a key or a combination from the keyboard. */

import { useEffect, useRef } from "react";
import { api } from "../api";
import { isModifier, keyOfCode, sortKeys } from "./keys";

/**
 * While `active`, the next key or combination typed is handed to `onKeys`, modifiers first, by
 * side; a modifier alone counts when it is released without another key. Escape calls `onCancel`.
 * Shortcuts are suspended meanwhile: one could otherwise swallow the combination being recorded.
 */
export function useCapture(active: boolean, onKeys: (keys: string[]) => void, onCancel: () => void) {
  // The latest callbacks, so that a new render does not restart the capture.
  const handlers = useRef({ onKeys, onCancel });
  handlers.current = { onKeys, onCancel };

  useEffect(() => {
    if (!active) return;
    void api.suspendShortcuts(true).catch(() => {});
    let lone: string | null = null;
    // Modifiers held, by side, as their own key events tell.
    const held = new Set<string>();
    const down = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement;
      if (target.closest("input, textarea, .cm-editor")) return;
      e.preventDefault();
      e.stopPropagation();
      // Escape cancels; the list still offers the Escape key.
      if (e.code === "Escape") return handlers.current.onCancel();
      const key = keyOfCode(e.code);
      if (!key) return;
      if (isModifier(key)) {
        held.add(key);
        lone = key;
        return;
      }
      // Modifiers held since before the capture started only show in the flags.
      const flags: [boolean, string][] = [
        [e.ctrlKey, "control"],
        [e.altKey, "alt"],
        [e.shiftKey, "shift"],
        [e.metaKey, "gui"],
      ];
      const mods = flags.flatMap(([on, family]) => {
        if (!on) return [];
        const sides = [...held].filter((k) => k.endsWith(`_${family}`));
        return sides.length ? sides : [`left_${family}`];
      });
      handlers.current.onKeys(sortKeys([...mods, key]));
    };
    const up = (e: KeyboardEvent) => {
      const key = keyOfCode(e.code);
      if (lone && key === lone) handlers.current.onKeys([lone]);
      if (key) held.delete(key);
    };
    // Shortcuts must not stay suspended while the user is elsewhere.
    const leave = () => handlers.current.onCancel();
    window.addEventListener("keydown", down, true);
    window.addEventListener("keyup", up, true);
    window.addEventListener("blur", leave);
    return () => {
      window.removeEventListener("keydown", down, true);
      window.removeEventListener("keyup", up, true);
      window.removeEventListener("blur", leave);
      void api.suspendShortcuts(false).catch(() => {});
    };
  }, [active]);
}
