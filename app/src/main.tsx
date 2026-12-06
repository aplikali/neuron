import React from "react";
import ReactDOM from "react-dom/client";

// The same page serves the main window and the menu bar popover; each loads only its own code
// and styles.
const root = ReactDOM.createRoot(document.getElementById("root") as HTMLElement);
const view = window.__NEURON_VIEW__ === "popover" ? import("./popover/Popover") : import("./editor/Editor");
view.then(({ default: View }) =>
  root.render(
    <React.StrictMode>
      <View />
    </React.StrictMode>,
  ),
);
