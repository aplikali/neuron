import { useEffect, useRef, useState } from "react";
import { Icon } from "../icons";
import { CATEGORIES, MEDIA, MODIFIERS, MediaIcon, fold, haystack, keyLabel, keyName, mainKey } from "./keys";
import type { Action } from "./profile";

/** The key of a `keys` or `media` action, and its modifiers. */
function parts(action: Action | undefined): { key: string | null; modifiers: string[] } {
  if (action?.type === "media") return { key: action.media, modifiers: [] };
  if (action?.type !== "keys") return { key: null, modifiers: [] };
  const key = mainKey(action.keys);
  return { key, modifiers: action.keys.filter((k) => k !== key) };
}

export function Modifiers({ action, onToggle }: { action: Action | undefined; onToggle: (key: string) => void }) {
  return (
    <div className={`mods ${action?.type === "media" ? "dis" : ""}`}>
      {MODIFIERS.map(([key, symbol, name]) => (
        <button
          key={key}
          className={action?.type === "keys" && action.keys.includes(key) ? "on" : ""}
          title={keyName(key)}
          onClick={() => onToggle(key)}
        >
          <b>{symbol}</b>
          {name}
        </button>
      ))}
    </div>
  );
}

/** Picks a key from a searchable list, by category. */
export function KeyPicker({
  action,
  subtitle,
  color,
  keysOnly = false,
  onPick,
  onToggleModifier,
  onClose,
}: {
  action: Action | undefined;
  subtitle: string;
  color: string;
  /** Leave the media keys out, for what must be a keyboard key. */
  keysOnly?: boolean;
  onPick: (key: string) => void;
  onToggleModifier: (key: string) => void;
  onClose: () => void;
}) {
  const current = parts(action).key;
  const categories = keysOnly ? CATEGORIES.filter((c) => c.id !== "media") : CATEGORIES;
  const [category, setCategory] = useState(
    () => categories.find((c) => current && c.keys.includes(current))?.id ?? "fn",
  );
  const [query, setQuery] = useState("");
  const search = useRef<HTMLInputElement>(null);

  useEffect(() => search.current?.focus(), []);

  const words = fold(query.trim()).split(/\s+/).filter(Boolean);
  const sections = words.length
    ? categories
        .map((c) => ({ c, keys: c.keys.filter((k) => words.every((w) => haystack(k).includes(w))) }))
        .filter((s) => s.keys.length)
    : categories.filter((c) => c.id === category).map((c) => ({ c, keys: c.keys }));

  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      e.stopPropagation();
      onClose();
    }
  };

  return (
    <>
      <div className="pk-back" onClick={onClose} />
      <div className="pk" style={{ "--c": color } as React.CSSProperties} onKeyDown={onKey}>
        <div className="pk-h">
          <div>
            <b>Choisir une touche</b>
            <span>
              <i />
              {subtitle}
            </span>
          </div>
          <button className="x" title="Fermer" onClick={onClose}>
            <Icon name="x" />
          </button>
        </div>
        <label className="pk-s">
          <Icon name="search" />
          <input
            ref={search}
            placeholder="Rechercher : F13, Entrée, flèche, volume…"
            value={query}
            autoComplete="off"
            spellCheck={false}
            onChange={(e) => setQuery(e.target.value)}
            // Enter in the search picks the first key; a focused key picks itself.
            onKeyDown={(e) => e.key === "Enter" && sections[0] && onPick(sections[0].keys[0])}
          />
        </label>
        <div className="pk-b">
          <div className="pk-cats">
            {categories.map((c) => (
              <button
                key={c.id}
                className={!words.length && category === c.id ? "on" : ""}
                onClick={() => {
                  setCategory(c.id);
                  setQuery("");
                }}
              >
                {c.name}
                <span>{c.keys.length}</span>
              </button>
            ))}
          </div>
          <div className="pk-grid">
            {sections.length === 0 && <p className="pk-empty">Aucune touche ne correspond à « {query} ».</p>}
            {sections.map(({ c, keys }) => {
              const wide = c.wide || words.length > 0;
              return (
                <div key={c.id}>
                  <div className="pk-sec">{c.name}</div>
                  <div className={`pk-g ${wide ? "wide" : ""}`}>
                    {keys.map((k) => (
                      <button
                        key={k}
                        className={`pkey ${k === current ? "on" : ""}`}
                        title={keyName(k)}
                        onClick={() => onPick(k)}
                      >
                        <span className="kl">{MEDIA[k] ? <MediaIcon media={k} /> : keyLabel(k)}</span>
                        {wide && <span className="kn">{keyName(k)}</span>}
                      </button>
                    ))}
                  </div>
                </div>
              );
            })}
          </div>
        </div>
        <div className="pk-f">
          <span>Modificateurs</span>
          <Modifiers action={action} onToggle={onToggleModifier} />
          <div className="res">
            {action?.type === "media" ? (
              <kbd>
                <MediaIcon media={action.media} />
              </kbd>
            ) : action?.type === "keys" ? (
              action.keys.map((k) => <kbd key={k}>{keyLabel(k)}</kbd>)
            ) : null}
          </div>
        </div>
      </div>
    </>
  );
}
