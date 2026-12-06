/// <reference types="vite/client" />

interface Window {
  /** Set by the window that loads the page: `"popover"` for the menu bar popover. */
  __NEURON_VIEW__?: string;
}
