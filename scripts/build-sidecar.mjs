import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { join } from "node:path";

const rustc = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
const host = /^host:\s*(\S+)$/m.exec(rustc)?.[1];
if (!host) throw new Error("Could not determine the Rust host target.");

const destinationDir = join("src-tauri", "binaries");
mkdirSync(destinationDir, { recursive: true });

if (process.argv.includes("--universal")) {
  // A universal Tauri build needs a universal sidecar named after the
  // universal-apple-darwin target triple. lipo merges both host builds.
  if (process.platform !== "darwin") {
    throw new Error("A universal sidecar can only be built on macOS.");
  }
  const targets = ["aarch64-apple-darwin", "x86_64-apple-darwin"];
  for (const target of targets) {
    execFileSync(
      "cargo",
      ["build", "--release", "-p", "snb-updater", "--target", target],
      { stdio: "inherit" },
    );
  }
  const destination = join(destinationDir, "snb-updater-universal-apple-darwin");
  execFileSync(
    "lipo",
    [
      "-create",
      "-output",
      destination,
      ...targets.map((target) => join("target", target, "release", "snb-updater")),
    ],
    { stdio: "inherit" },
  );
  console.log(`Universal sidecar ready: ${destination}`);
} else {
  execFileSync("cargo", ["build", "--release", "-p", "snb-updater"], { stdio: "inherit" });
  const suffix = host.includes("windows") ? ".exe" : "";
  const source = join("target", "release", `snb-updater${suffix}`);
  const destination = join(destinationDir, `snb-updater-${host}${suffix}`);
  copyFileSync(source, destination);
  console.log(`Sidecar ready: ${destination}`);
}
