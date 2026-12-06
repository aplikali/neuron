import { api, type DeviceStatus, type PanelState } from "../api";
import { Icon, Logo, type IconName } from "../icons";
import { lowestBattery } from "./device";

/** A battery at or below this level is low. */
export const LOW = 15;

export type Section = "profiles" | "devices";

const SECTIONS: [Section | null, IconName, string][] = [
  ["profiles", "sliders", "Profils"],
  ["devices", "devices", "Appareils"],
  [null, "keys", "Raccourcis"],
  [null, "script", "Scripts"],
];

/** One icon per section, and Neuron's on/off switch at the bottom. */
export function Rail({
  section,
  panel,
  devices,
  onSection,
}: {
  section: Section;
  panel: PanelState | null;
  devices: DeviceStatus[];
  onSection: (section: Section) => void;
}) {
  const running = panel?.status === "active";
  const warning = devices.some((d) => d.error || (lowestBattery(d) ?? 100) <= LOW);
  const status =
    panel?.status === "needs_access"
      ? "Neuron n’a pas accès à l’Accessibilité"
      : panel?.status === "failed"
        ? `Erreur : ${panel.error ?? "?"}`
        : running
          ? "Neuron est actif · cliquer pour le mettre en pause"
          : "Neuron est en pause · cliquer pour reprendre";
  return (
    <nav className="rail">
      <div className="drag" data-tauri-drag-region />
      <Logo />
      {SECTIONS.map(([id, icon, label]) => (
        <button
          key={label}
          className={`sec ${id === section ? "on" : ""} ${id ? "" : "soon"}`}
          title={id ? undefined : "Arrive dans une prochaine version"}
          onClick={() => id && onSection(id)}
        >
          <span className="si">
            <Icon name={icon} />
            {id === "devices" && warning && <span className="badge" />}
          </span>
          <span className="sl">{label}</span>
        </button>
      ))}
      <button
        className={`power ${running ? "on" : ""} ${panel?.status === "needs_access" || panel?.status === "failed" ? "warn" : ""}`}
        disabled={panel?.status === "needs_access"}
        aria-label={status}
        data-tip={status}
        onClick={() => api.togglePause()}
      >
        <Icon name="power" />
      </button>
    </nav>
  );
}
