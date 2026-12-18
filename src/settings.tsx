import React from "react";
import ReactDOM from "react-dom/client";
import "@fontsource-variable/manrope";
import "./styles.css";
import SettingsApp from "./SettingsApp";
import { resolveLanguage, strings } from "./i18n";
import { isMacOS } from "./platform";

document.documentElement.classList.toggle("is-macos", isMacOS);
const initialLang = resolveLanguage(undefined);
document.documentElement.lang = initialLang;
document.title = strings[initialLang].settingsWindowTitle;

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <SettingsApp />
  </React.StrictMode>,
);
