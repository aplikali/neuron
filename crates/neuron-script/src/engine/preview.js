// The preview runtime has no access to the live API. It can only record text
// and validate keys and delays. Timer callbacks are deliberately never run.
(record, validate, timerDelay) => {
  const string = value => {
    if (typeof value !== "string") throw new TypeError("Chaîne de caractères attendue");
    return value;
  };
  const number = value => {
    if (typeof value !== "number") throw new TypeError("Nombre attendu");
    return Number.isFinite(value) && value >= 0 ? value : 0;
  };
  const show = value => {
    if (typeof value === "string") return value;
    try {
      return JSON.stringify(value) ?? String(value);
    } catch {
      return "[objet]";
    }
  };
  globalThis.console = {
    log: (...args) => record(args.map(show).join(" ")),
  };
  globalThis.neuron = {
    type: text => record("Saisie · " + string(text)),
    press: keys => {
      validate(keys);
      record("Raccourci · " + keys);
    },
    shell: command => {
      string(command);
      record("Commande système ignorée");
    },
    profile: { set: id => record("Profil · " + string(id)) },
    hud: {
      text: text => record("HUD · " + string(text)),
      list(items, index) {
        if (!Array.isArray(items)) throw new TypeError("Liste attendue");
        for (const item of items) string(item);
        const selected = arguments.length > 1 ? Math.trunc(number(index)) : 0;
        record("HUD · " + show(items) + " · index " + selected);
      },
      hide: () => record("HUD · Masquer"),
    },
  };
  let timer = 0;
  globalThis.setTimeout = function (fn, delay) {
    if (typeof fn !== "function") throw new TypeError("Fonction attendue");
    if (arguments.length > 1 && typeof delay !== "number") throw new TypeError("Nombre attendu");
    const ms = arguments.length > 1 ? timerDelay(delay) : 0;
    record("Minuterie ignorée · " + ms + " ms");
    return ++timer;
  };
  globalThis.clearTimeout = function (id) {
    if (!arguments.length) return;
    if (typeof id !== "number" || id < 0 || id > 0xffffffff) throw new TypeError("Identifiant invalide");
    record("Annulation de la minuterie " + Math.trunc(id));
  };
};
