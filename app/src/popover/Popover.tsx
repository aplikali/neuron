import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, type DeviceStatus, type LayerInfo, type LayerMode, type PanelState } from "../api";
import { Icon, Logo } from "./icons";
import "./popover.css";

const LAYER_COLORS = ["#5b8def", "#ec8a4e", "#3dbd8c", "#9b87e6", "#e0698f", "#d4b24c"];
const TILES = [
  "linear-gradient(160deg,#7393de,#40579f)",
  "linear-gradient(160deg,#d8a650,#a86c22)",
  "linear-gradient(160deg,#d6625b,#9c2c36)",
  "linear-gradient(160deg,#4fb58a,#23795a)",
  "linear-gradient(160deg,#a083e0,#6a4fb0)",
];
/** How a mode engages a layer, then what an engaged layer says. */
const MODE: Record<LayerMode, [string, string]> = {
  hold: ["Maintenir", "maintenu"],
  toggle: ["Basculer", "basculé"],
  move_to: ["Aller à", "actif"],
  one_shot: ["Une fois", "pour un appui"],
};
/** A battery at or below this level is low. */
const LOW = 15;

/** The rows that unfold a list. */
type Section = "profiles" | "layers" | "devices";

function monogram(name: string): string {
  const words = name.trim().split(/\s+/);
  const letters = words.length > 1 ? words[0][0] + words[1][0] : name.slice(0, 2);
  return letters.toUpperCase();
}

/** A stable gradient per profile, from its id. */
function tile(id: string): string {
  let hash = 0;
  for (const c of id) hash = (hash * 31 + c.charCodeAt(0)) >>> 0;
  return TILES[hash % TILES.length];
}

function layerColor(index: number): React.CSSProperties {
  return { "--c": LAYER_COLORS[index % LAYER_COLORS.length] } as React.CSSProperties;
}

/** The lowest battery among the devices: the device, the side of a split keyboard, the level. */
function weakestBattery(devices: DeviceStatus[]): [string, string, number] | null {
  const levels = devices.flatMap((d) =>
    (
      [
        ["", d.battery],
        ["G", d.batteryLeft],
        ["D", d.batteryRight],
      ] as const
    ).flatMap(([side, level]) => (level === null ? [] : [[d.name, side, level] as [string, string, number]])),
  );
  return levels.reduce<[string, string, number] | null>((low, b) => (!low || b[2] < low[2] ? b : low), null);
}

function Battery({ level, side, charging }: { level: number; side?: string; charging?: boolean | null }) {
  const width = Math.max(1.6, (15.5 * level) / 100);
  const tone = level <= LOW ? "low" : level < 35 ? "mid" : "";
  return (
    <span className={`bat ${tone}`}>
      {side && <span className="side">{side}</span>}
      <svg viewBox="0 0 24 12">
        <rect x=".75" y=".75" width="19.5" height="10.5" rx="3" fill="none" stroke="currentColor" strokeOpacity=".5" />
        <rect x="21.5" y="4" width="1.8" height="4" rx=".9" fill="currentColor" fillOpacity=".5" />
        <rect x="2.5" y="2.5" width={width} height="7" rx="1.6" className="f" />
      </svg>
      {level} %{charging && <Icon name="bolt" className="chg" />}
    </span>
  );
}

function DeviceItem({ device }: { device: DeviceStatus }) {
  const icon = device.kind === "mouse" ? "mouse" : device.kind === "keypad" ? "keypad" : "split";
  const meta = device.asleep ? "En veille" : device.dpi !== null ? `${device.dpi.toLocaleString("fr-FR")} DPI` : null;
  return (
    <div className="it dv">
      <span className="ico">
        <Icon name={icon} />
      </span>
      <span className="nm">{device.name}</span>
      {device.error && <span className="wt">erreur</span>}
      <div className="r">
        {meta && <span className="meta">{meta}</span>}
        {device.battery !== null && <Battery level={device.battery} charging={device.charging} />}
        {device.batteryLeft !== null && <Battery side="G" level={device.batteryLeft} />}
        {device.batteryRight !== null && <Battery side="D" level={device.batteryRight} />}
      </div>
    </div>
  );
}

/** What engages `layer`, for the list: a button of the profile, if any (a shortcut may as well). */
function engagement(layer: LayerInfo, index: number): string {
  if (index === 0) return "Toujours actif";
  const engager = layer.engagedBy[0];
  return engager ? `${MODE[engager.mode][0]} · ${engager.input}` : "";
}

/** How the layer in effect came to be, for its row, when only one button engages it. */
function engaged(layer: LayerInfo, index: number, manual: boolean): string {
  if (index === 0) return "Toujours actif";
  if (manual) return "Choisi à la main";
  const engager = layer.engagedBy.length === 1 ? layer.engagedBy[0] : null;
  if (!engager) return "actif";
  return engager.mode === "hold" ? `${MODE.hold[1]} · ${engager.input}` : MODE[engager.mode][1];
}

/** A summary row: what is in effect, and a chevron that unfolds the list under it. */
function Row({
  open,
  onToggle,
  className = "",
  style,
  children,
}: {
  open: boolean;
  onToggle: () => void;
  className?: string;
  style?: React.CSSProperties;
  children: React.ReactNode;
}) {
  return (
    <button className={`row ${open ? "open" : ""} ${className}`} style={style} aria-expanded={open} onClick={onToggle}>
      {children}
      <span className="chev">
        <Icon name="chevron" />
      </span>
    </button>
  );
}

export default function Popover() {
  const [panel, setPanel] = useState<PanelState | null>(null);
  const [devices, setDevices] = useState<DeviceStatus[] | null>(null);
  const [open, setOpen] = useState<Section | null>(null);
  const root = useRef<HTMLDivElement>(null);

  const loadPanel = useCallback(() => {
    api.panelState().then(setPanel, () => {});
  }, []);
  const loadDevices = useCallback(() => {
    api.devices().then(setDevices, () => {});
  }, []);

  useEffect(() => {
    loadPanel();
    loadDevices();
    const unlisten = [
      listen("routing-changed", loadPanel),
      getCurrentWindow().onFocusChanged(({ payload: focused }) => {
        if (focused) {
          // Opening the popover shows fresh device data.
          loadPanel();
          loadDevices();
        } else {
          // It opens again folded.
          setOpen(null);
        }
      }),
    ];
    return () => unlisten.forEach((p) => p.then((stop) => stop()));
  }, [loadPanel, loadDevices]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // Escape folds the open list first, then closes the popover.
      if (e.key === "Escape") {
        if (open) setOpen(null);
        else api.hidePopover();
      }
      if (e.metaKey && e.key === "q") api.quit();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open]);

  // The window takes the height of its content, as far as the screen allows.
  useLayoutEffect(() => {
    const element = root.current;
    if (!element) return;
    const fit = () => api.fitPopover(Math.ceil(element.offsetHeight));
    const observer = new ResizeObserver(fit);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  if (!panel) return <div className="pop" ref={root} />;

  const running = panel.status === "active";
  const toggle = (section: Section) => setOpen(open === section ? null : section);
  const status =
    panel.status === "needs_access"
      ? ["warn", "Suspendu · accès manquant"]
      : panel.status === "paused"
        ? ["paused", "En pause · touches d’origine"]
        : panel.status === "failed"
          ? ["warn", `Erreur : ${panel.error ?? "?"}`]
          : ["", "Actif"];
  const warnings = [
    ...panel.broken.map((id) => `${id}.json est illisible : ce profil est ignoré.`),
    ...(panel.shortcutsBroken ? ["shortcuts.json est illisible : aucun raccourci n’est actif."] : []),
    ...(panel.scriptError ? [`Script : ${panel.scriptError}`] : []),
  ];

  const profile = panel.profiles.find((p) => p.id === panel.active);
  const count = panel.profiles.length;

  // Paused, the base layer is what applies.
  const layerIndex = running
    ? Math.max(
        0,
        panel.layers.findIndex((l) => l.id === panel.currentLayer),
      )
    : 0;
  const layer = panel.layers[layerIndex];
  const layerLit = running && layerIndex > 0;

  const weakest = devices && weakestBattery(devices);
  const deviceError = devices?.some((d) => d.error) ?? false;
  const deviceWarning = deviceError
    ? "Un appareil ne répond pas"
    : weakest && weakest[2] <= LOW
      ? "Batterie faible"
      : null;
  const devicesSummary =
    devices === null
      ? "Lecture…"
      : devices.length === 0
        ? "Aucun détecté"
        : [
            `${devices.length} connecté${devices.length > 1 ? "s" : ""}`,
            weakest && `${weakest[0]}${weakest[1] && ` ${weakest[1]}`} ${weakest[2]} %`,
          ]
            .filter(Boolean)
            .join(" · ");

  return (
    <div className="pop" ref={root}>
      <div className="ph">
        <Logo />
        <div>
          <div className="t">Neuron</div>
          <div className="s">
            <i className={status[0]} />
            {status[1]}
          </div>
        </div>
        <button
          className={`sw ${running ? "on" : ""}`}
          disabled={panel.status === "needs_access"}
          title={panel.paused ? "Reprendre" : "Mettre en pause"}
          onClick={() => api.togglePause()}
        />
      </div>

      {panel.status === "needs_access" && (
        <div className="ban">
          <b>Neuron n’a pas accès à l’Accessibilité</b>
          <p>Il ne voit pas les touches : chaque appareil envoie ses touches d’origine.</p>
          <button className="btn" onClick={() => api.openAccessibility()}>
            Ouvrir Réglages Système
          </button>
        </div>
      )}
      {warnings.length > 0 && (
        <div className="warns">
          {warnings.map((w) => (
            <p key={w}>{w}</p>
          ))}
        </div>
      )}

      <div className="hr" />
      <div className="rows">
        <Row open={open === "profiles"} onToggle={() => toggle("profiles")}>
          <span className="sq" style={{ background: profile ? tile(profile.id) : "rgba(255,255,255,.06)" }}>
            {profile && monogram(profile.name)}
            {profile && running && <span className="run" />}
          </span>
          <span className="tx">
            <span className="nm">{profile?.name ?? "Aucun profil"}</span>
            <span className="sb">{count > 1 ? `Profil · ${count} au total` : "Profil"}</span>
          </span>
        </Row>
        {open === "profiles" && (
          <div className="items">
            {panel.profiles.map((p) => {
              const on = p.id === panel.active;
              return (
                <button
                  key={p.id}
                  className={`it ${on ? "on" : ""}`}
                  onClick={() => {
                    if (on) return;
                    api.selectProfile(p.id);
                    setOpen(null);
                  }}
                >
                  <span className="mini" style={{ background: tile(p.id) }}>
                    {monogram(p.name)}
                  </span>
                  <span className="nm">{p.name}</span>
                  {on && (
                    <span className="ck">
                      <Icon name="check" />
                    </span>
                  )}
                </button>
              );
            })}
          </div>
        )}

        {panel.status !== "needs_access" && layer && (
          <>
            <Row
              open={open === "layers"}
              onToggle={() => toggle("layers")}
              className={`${layerLit ? "lit" : ""} ${running ? "" : "dim"}`}
              style={layerColor(layerIndex)}
            >
              <span className="sq">
                <span className="dot" />
              </span>
              <span className="tx">
                <span className="nm">{layer.name}</span>
                <span className="sb">
                  Layer ·{" "}
                  {running ? engaged(layer, layerIndex, panel.manualLayer) : panel.paused ? "en pause" : "inactif"}
                </span>
              </span>
            </Row>
            {open === "layers" && (
              <>
                <div className={`items ${running ? "" : "dim"}`}>
                  {panel.layers.map((l, i) => {
                    const lit = running && i === layerIndex;
                    return (
                      <button
                        key={l.id}
                        className={`it ly ${lit ? "lit" : ""}`}
                        style={layerColor(i)}
                        disabled={!running}
                        onClick={() => !lit && api.pickLayer(l.id)}
                      >
                        <span className="dot" />
                        <span className="nm">{l.name}</span>
                        {lit && i > 0 && panel.manualLayer && <span className="tag">à la main</span>}
                        <span className="how">{engagement(l, i)}</span>
                      </button>
                    );
                  })}
                </div>
                <p className="hint">
                  {running
                    ? "Un clic engage un layer jusqu’au prochain changement, ici ou par un bouton. Base revient au fonctionnement normal."
                    : "Les layers ne s’appliquent pas pour l’instant. Les boutons sans touche d’origine, comme le clic annulaire, ne font rien."}
                </p>
              </>
            )}
          </>
        )}

        <Row open={open === "devices"} onToggle={() => toggle("devices")}>
          <span className="sq dev">
            <Icon name="devices" />
          </span>
          <span className="tx">
            <span className="nm">Appareils</span>
            <span className="sb">{devicesSummary}</span>
          </span>
          {deviceWarning && <span className="wdot" title={deviceWarning} />}
        </Row>
        {open === "devices" && (
          <div className="items">
            {devices === null && <p className="hint">Lecture des appareils…</p>}
            {devices?.length === 0 && <p className="hint">Aucun appareil Razer ou Dygma détecté.</p>}
            {devices?.map((d) => (
              <DeviceItem key={d.id} device={d} />
            ))}
          </div>
        )}
      </div>

      <div className="hr" />
      <div className="foot">
        <button className="mr" onClick={() => api.reloadConfig()}>
          Recharger la configuration
        </button>
        <button className="mr" onClick={() => api.openConfigFolder()}>
          Ouvrir le dossier de configuration
        </button>
        <button className="mr" onClick={() => api.openMain()}>
          Ouvrir Neuron
        </button>
        <button className="mr" onClick={() => api.quit()}>
          Quitter Neuron<kbd>⌘Q</kbd>
        </button>
      </div>
    </div>
  );
}
