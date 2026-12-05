import React from "react";
import ReactDOM from "react-dom/client";
import "@fontsource-variable/manrope";
import "./styles.css";
import App from "./App";
import { isMacOS } from "./platform";

// The macOS build uses the native traffic lights over the custom title bar.
document.documentElement.classList.toggle("is-macos", isMacOS);

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
