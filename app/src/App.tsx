import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import "./App.css";

/** Mirrors `neuron_io::DeviceStatus` (serde camelCase). */
type DeviceStatus = {
  id: string;
  name: string;
  kind: "mouse" | "keypad" | "keyboard" | "other" | null;
  vendorId: number;
  productId: number;
  firmware: string | null;
  battery: number | null;
  batteryLeft: number | null;
  batteryRight: number | null;
  charging: boolean | null;
  dpi: number | null;
  dpiStage: number | null;
  dpiStages: number[];
  pollingHz: number | null;
  activeLayer: number | null;
  asleep: boolean;
  error: string | null;
};

const KIND_LABEL: Record<string, string> = {
  mouse: "Souris",
  keypad: "Keypad",
  keyboard: "Clavier",
  other: "Appareil",
};

const REFRESH_MS = 30_000;

function Battery({ label, level, charging }: { label?: string; level: number; charging?: boolean | null }) {
  const tone = level <= 15 ? "low" : level <= 35 ? "mid" : "ok";
  return (
    <div className="battery" title={`${level} %`}>
      {label && <span className="battery-label">{label}</span>}
      <span className="battery-bar">
        <span className={`battery-fill ${tone}`} style={{ width: `${level}%` }} />
      </span>
      <span className="battery-value">
        {level} %{charging ? " ⚡︎" : ""}
      </span>
    </div>
  );
}

function DeviceCard({ device }: { device: DeviceStatus }) {
  const kind = KIND_LABEL[device.kind ?? "other"];
  return (
    <article className="card">
      <header>
        <div>
          <h2>{device.name}</h2>
          <p className="meta">
            {kind} · {device.id}
            {device.firmware && <> · firmware {device.firmware}</>}
          </p>
        </div>
        <span className={`status ${device.error ? "warn" : "ok"}`}>
          {device.asleep ? "en veille" : device.error ? "erreur" : "connecté"}
        </span>
      </header>

      {device.battery !== null && <Battery level={device.battery} charging={device.charging} />}
      {device.batteryLeft !== null && <Battery label="Gauche" level={device.batteryLeft} />}
      {device.batteryRight !== null && <Battery label="Droite" level={device.batteryRight} />}

      {device.dpi !== null && (
        <div className="row">
          <span className="row-label">DPI</span>
          <span className="stages">
            {device.dpiStages.map((dpi, i) => (
              <span key={i} className={`stage ${device.dpiStage === i + 1 ? "active" : ""}`}>
                {dpi}
              </span>
            ))}
          </span>
        </div>
      )}
      {device.pollingHz !== null && (
        <div className="row">
          <span className="row-label">Fréquence</span>
          <span>{device.pollingHz} Hz</span>
        </div>
      )}
      {device.activeLayer !== null && (
        <div className="row">
          <span className="row-label">Layer actif</span>
          <span>{device.activeLayer}</span>
        </div>
      )}
      {device.error && <p className="error">{device.error}</p>}
    </article>
  );
}

export default function App() {
  const [devices, setDevices] = useState<DeviceStatus[]>([]);
  const [loading, setLoading] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const [updatedAt, setUpdatedAt] = useState<Date | null>(null);

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      setDevices(await invoke<DeviceStatus[]>("devices"));
      setFailure(null);
      setUpdatedAt(new Date());
    } catch (e) {
      setFailure(String(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    refresh();
    const timer = setInterval(refresh, REFRESH_MS);
    return () => clearInterval(timer);
  }, [refresh]);

  return (
    <main>
      <header className="top">
        <div>
          <h1>Neuron</h1>
          <p className="meta">
            {devices.length} appareil{devices.length > 1 ? "s" : ""}
            {updatedAt && <> · mis à jour à {updatedAt.toLocaleTimeString("fr-FR")}</>}
          </p>
        </div>
        <button onClick={refresh} disabled={loading}>
          {loading ? "Lecture…" : "Actualiser"}
        </button>
      </header>
      {failure && <p className="error">{failure}</p>}
      <section className="grid">
        {devices.map((d) => (
          <DeviceCard key={d.id} device={d} />
        ))}
      </section>
      {!loading && devices.length === 0 && !failure && <p className="empty">Aucun appareil Razer ou Dygma détecté.</p>}
    </main>
  );
}
