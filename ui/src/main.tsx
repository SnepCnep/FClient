import "@fontsource-variable/geist";
import "@fontsource-variable/geist-mono";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import "./app.css";
import Overlay, { overlayKind } from "./overlay/Overlay";

// The in-game overlay's windows load this page too, with #overlay=panel, widget or toast.
const overlay = overlayKind();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {overlay ? <Overlay kind={overlay} /> : <App />}
  </StrictMode>,
);
