import React from "react";
import ReactDOM from "react-dom/client";
import "@fontsource-variable/manrope";
import "./styles.css";
import App from "./App";
import { resolveLanguage, strings } from "./i18n";
import { isMacOS } from "./platform";

// The macOS build uses the native traffic lights over the custom title bar.
document.documentElement.classList.toggle("is-macos", isMacOS);
const initialLang = resolveLanguage(undefined);
document.documentElement.lang = initialLang;
document.title = strings[initialLang].windowTitle;

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
