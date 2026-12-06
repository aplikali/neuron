import { useEffect, useRef, useState, type CSSProperties } from "react";
import { layerColor } from "../shared";

/** What the looks of the keys mean, behind a "?" in the corner. */
export function Legend({ color }: { color: string }) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const outside = (e: MouseEvent) => {
      if (!root.current?.contains(e.target as Node)) setOpen(false);
    };
    window.addEventListener("mousedown", outside);
    return () => window.removeEventListener("mousedown", outside);
  }, [open]);

  const rows: [string, CSSProperties, string][] = [
    ["def", { "--c": color } as CSSProperties, "Défini sur ce layer"],
    ["inh", { "--c": layerColor(0) } as CSSProperties, "Repris d’un layer en dessous"],
    ["nat", {}, "Rôle d’origine, sans Neuron"],
    ["off", { "--c": color } as CSSProperties, "Ne fait rien"],
    ["lyr", { "--t": layerColor(1) } as CSSProperties, "Change de layer"],
  ];
  return (
    <div className="help" ref={root}>
      {open && (
        <div className="help-pop">
          {rows.map(([st, style, text]) => (
            <div key={st} className="lg">
              <span className={`cap ${st}`} style={style} />
              {text}
            </div>
          ))}
        </div>
      )}
      <button className={`help-btn ${open ? "on" : ""}`} title="Légende" onClick={() => setOpen(!open)}>
        ?
      </button>
    </div>
  );
}
