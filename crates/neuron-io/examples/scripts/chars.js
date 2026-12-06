// Cycles through characters: each call to next() moves to the next one, shown in the HUD, and
// commit() types it. Bind next() to shortcuts such as alt+e, and commit() to the release of alt.

let current = null;

export function next(event, chars) {
  // One press, one step: a held key's repeats neither move on nor open a new picker.
  if (event.repeat) return;
  // Two shortcuts can share a combination (one per device) with different characters.
  const id = `${event.combo} ${chars}`;
  if (current?.id === id) {
    current.index = (current.index + 1) % current.list.length;
  } else {
    commit();
    let list = [...chars];
    if (event.capsLock) list = list.map(upper);
    current = { id, list, index: 0 };
  }
  neuron.hud.list(current.list, current.index);
}

export function commit() {
  if (!current) return;
  neuron.type(current.list[current.index]);
  neuron.hud.hide();
  current = null;
}

// "é" gives "É". A character whose capital is longer, such as "ß" ("SS"), stays as it is.
function upper(c) {
  const up = c.toUpperCase();
  return [...up].length === 1 ? up : c;
}
