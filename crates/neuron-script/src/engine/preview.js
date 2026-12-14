// The preview runtime has no access to the live API. It can only record text
// and validate a key combination. Timer callbacks are deliberately never run.
(record, validate) => {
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
    type: text => record("Saisie · " + text),
    press: keys => {
      validate(keys);
      record("Raccourci · " + keys);
    },
    shell: () => record("Commande système ignorée"),
    profile: { set: id => record("Profil · " + id) },
    hud: {
      text: text => record("HUD · " + text),
      list: (items, index = 0) => record("HUD · " + show(items) + " · index " + index),
      hide: () => record("HUD · Masquer"),
    },
  };
  let timer = 0;
  globalThis.setTimeout = (fn, delay = 0) => {
    if (typeof fn !== "function") throw new TypeError("Fonction attendue");
    record("Minuterie ignorée · " + delay + " ms");
    return ++timer;
  };
  globalThis.clearTimeout = id => record("Annulation de la minuterie " + id);
};
