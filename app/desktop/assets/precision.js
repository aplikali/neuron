// Show a short hint while playing.
export function precision(event) {
  if (event.repeat) return;

  neuron.hud.text("Précision");
  setTimeout(() => neuron.hud.hide(), 800);
}
