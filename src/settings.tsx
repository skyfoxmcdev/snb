import React from "react";
import ReactDOM from "react-dom/client";
import "@fontsource-variable/manrope";
import "./styles.css";
import SettingsApp from "./SettingsApp";
import { isMacOS } from "./platform";

document.documentElement.classList.toggle("is-macos", isMacOS);

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <SettingsApp />
  </React.StrictMode>,
);
