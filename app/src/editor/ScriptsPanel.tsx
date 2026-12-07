import { Suspense, lazy, useState } from "react";
import { Icon } from "../icons";
import { comboCaps, type Shortcut } from "./shortcuts";
import { ConfirmItem, Rename, Switcher } from "./Switcher";

const CodeEditor = lazy(() => import("./CodeEditor"));

/** A new module: one function, called from a shortcut. */
function template(name: string): string {
  return `// Les fonctions exportées ici s’appellent depuis un raccourci : ${name}.bonjour(event)

export function bonjour(event) {
  neuron.hud.text("Bonjour");
}
`;
}

/** The names a module exports, which snippets call it by. */
function exportsOf(code: string): string[] {
  const names = code.matchAll(/export\s+(?:async\s+)?(?:function\*?\s*|const\s+|let\s+|var\s+)([A-Za-z_$][\w$]*)/g);
  return [...names].map((m) => m[1]);
}

const API: [string, string][] = [
  ['neuron.type("é")', "Tape du texte, accents et emoji compris"],
  ['neuron.press("gui+shift+4")', "Appuie sur une combinaison et la relâche"],
  ["neuron.hud.list(liste, i)", "Montre une liste, l’élément i en avant"],
  ['neuron.hud.text("Copié")', "Montre un message court"],
  ["neuron.hud.hide()", "Masque le HUD"],
  ['neuron.shell("open -a Notes")', "Lance une commande, sans l’attendre"],
  ["setTimeout(fn, ms)", "Comme dans un navigateur"],
  ["console.log(…)", "Écrit dans le journal de Neuron"],
];

const EVENT: [string, string][] = [
  ["event.combo", "La combinaison, ex. « alt+shift+e »"],
  ["event.input", "Sur un layer, l’entrée appuyée"],
  ["event.device", "L’appareil d’où vient l’appui"],
  ["event.capsLock", "Verr. maj est activé"],
  ["event.repeat", "L’appui se répète"],
  ["event.release", "Le raccourci part au relâchement"],
];

/** One module at a time: its code, whether it loads, the shortcuts that call it, and the API. */
export function ScriptsPanel({
  generation,
  paused,
  moduleErrors,
  scripts,
  shortcuts,
  scriptError,
  saveError,
  onEdit,
  onCreate,
  onDelete,
}: {
  /** Changes when the configuration is read again: the editor then shows the file's text. */
  generation: number;
  /** Neuron is paused: no module is loaded. */
  paused: boolean;
  /** Modules that failed at the last load, with why. */
  moduleErrors: Record<string, string>;
  scripts: { name: string; code: string }[];
  shortcuts: Shortcut[];
  /** The last error a script raised, as the menu bar shows it. */
  scriptError: string | null;
  saveError: string | null;
  /** Saves a little later, as typing goes. */
  onEdit: (name: string, code: string) => void;
  /** Whether the module could be created. */
  onCreate: (name: string, code: string) => Promise<boolean>;
  onDelete: (name: string) => void;
}) {
  const [chosen, setChosen] = useState<string | null>(null);
  const [naming, setNaming] = useState<string | null>(null);
  const script = scripts.find((s) => s.name === chosen) ?? scripts[0];

  const create = async (name: string) => {
    setNaming(null);
    const trimmed = name.trim();
    if (trimmed && (await onCreate(trimmed, template(trimmed)))) setChosen(trimmed);
  };

  const lead = (
    <span className="lead dev">
      <Icon name="script" />
    </span>
  );
  const users = script
    ? shortcuts.filter((s) => s.action.type === "script" && s.action.code.includes(`${script.name}.`))
    : [];
  const loadError = script ? (moduleErrors[script.name] ?? null) : null;
  const otherError = scriptError && !loadError && !scriptError.match(/^\w+\.js :/) ? scriptError : null;
  const exported = script ? exportsOf(script.code) : [];

  return (
    <>
      <section className="stage sp">
        <header className="shead" data-tauri-drag-region>
          {naming !== null ? (
            <Rename lead={lead} value={naming} onChange={setNaming} onDone={() => create(naming)} />
          ) : (
            <Switcher lead={lead} title={script ? `${script.name}.js` : "Aucun module"}>
              {(close) => (
                <>
                  <div className="mh">Modules</div>
                  {scripts.map((s) => (
                    <button
                      key={s.name}
                      className={`opt ${s.name === script?.name ? "on" : ""}`}
                      onClick={() => {
                        setChosen(s.name);
                        close();
                      }}
                    >
                      <span className="nm">{s.name}.js</span>
                      {s.name === script?.name && (
                        <span className="ck">
                          <Icon name="check" />
                        </span>
                      )}
                    </button>
                  ))}
                  <button
                    className="opt"
                    onClick={() => {
                      close();
                      setNaming("");
                    }}
                  >
                    <span className="mini add">
                      <Icon name="plus" />
                    </span>
                    <span className="nm">Nouveau module</span>
                  </button>
                  {script && (
                    <>
                      <div className="msep" />
                      <ConfirmItem
                        label={`Supprimer « ${script.name}.js »`}
                        confirm="Cliquer encore pour supprimer"
                        onConfirm={() => {
                          close();
                          onDelete(script.name);
                          setChosen(null);
                        }}
                      />
                    </>
                  )}
                </>
              )}
            </Switcher>
          )}
        </header>
        {saveError && <p className="save-error">{saveError}</p>}
        {script ? (
          <>
            <div className="codebox">
              <Suspense>
                <CodeEditor
                  key={`${script.name}/${generation}`}
                  doc={script.code}
                  onChange={(code) => onEdit(script.name, code)}
                />
              </Suspense>
            </div>
            <p className={`cstat ${loadError ? "bad" : paused ? "off" : ""}`}>
              <i />
              {loadError ? (
                loadError
              ) : paused ? (
                "Neuron est en pause : aucun module n’est chargé."
              ) : exported.length ? (
                <>
                  Chargé ·{" "}
                  {exported.map((e) => (
                    <code key={e}>{`${script.name}.${e}(…)`}</code>
                  ))}
                </>
              ) : (
                "Chargé · n’exporte aucune fonction"
              )}
            </p>
          </>
        ) : (
          <p className="empty sp-empty">
            Aucun module. Un module est un fichier JavaScript du dossier <code>scripts</code> ; « Nouveau module » en
            crée un.
          </p>
        )}
      </section>
      <aside className="insp ref">
        {otherError && (
          <div className="note warn">
            <b>Dernière erreur</b>
            <br />
            {otherError}
          </div>
        )}
        <div className="sh first">Utilisé par</div>
        {users.length ? (
          <div className="users">
            {users.map((s, i) => (
              <span key={i} className="combo">
                {comboCaps(s).map((c, j) => (
                  <kbd key={j}>{c}</kbd>
                ))}
                {s.on === "release" && <span className="rel">relâché</span>}
              </span>
            ))}
          </div>
        ) : (
          <p className="hint flush">Aucun raccourci n’appelle ce module.</p>
        )}
        <div className="sh">Ce qu’un script peut faire</div>
        <dl className="api">
          {API.map(([call, what]) => (
            <div key={call}>
              <dt>{call}</dt>
              <dd>{what}</dd>
            </div>
          ))}
        </dl>
        <div className="sh">L’appui, dans event</div>
        <dl className="api">
          {EVENT.map(([field, what]) => (
            <div key={field}>
              <dt>{field}</dt>
              <dd>{what}</dd>
            </div>
          ))}
        </dl>
      </aside>
    </>
  );
}
