/**
 * True when the launcher runs on macOS. The macOS build keeps the native
 * window frame and draws the content under the system traffic lights
 * (`titleBarStyle: "Overlay"` in `src-tauri/tauri.macos.conf.json`), so the
 * Windows-style window buttons must not be rendered there.
 */
export const isMacOS =
  typeof navigator !== "undefined" && /Macintosh|Mac OS X/i.test(navigator.userAgent);
