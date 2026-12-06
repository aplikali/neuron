/** Looks shared by the popover and the editor. */

/** Layer colors, by the layer's position in its profile. */
export const LAYER_COLORS = ["#5b8def", "#ec8a4e", "#3dbd8c", "#9b87e6", "#e0698f", "#d4b24c"];

export function layerColor(index: number): string {
  return LAYER_COLORS[index % LAYER_COLORS.length];
}

const TILES = [
  "linear-gradient(160deg,#7393de,#40579f)",
  "linear-gradient(160deg,#d8a650,#a86c22)",
  "linear-gradient(160deg,#d6625b,#9c2c36)",
  "linear-gradient(160deg,#4fb58a,#23795a)",
  "linear-gradient(160deg,#a083e0,#6a4fb0)",
];

/** Two letters for a profile tile. */
export function monogram(name: string): string {
  const words = name.trim().split(/\s+/);
  const letters = words.length > 1 ? words[0][0] + words[1][0] : name.trim().slice(0, 2);
  return letters.toUpperCase() || "?";
}

/** A stable gradient per profile, from its id. */
export function tile(id: string): string {
  let hash = 0;
  for (const c of id) hash = (hash * 31 + c.charCodeAt(0)) >>> 0;
  return TILES[hash % TILES.length];
}
