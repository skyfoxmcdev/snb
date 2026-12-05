import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { join } from "node:path";

const rustc = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
const host = /^host:\s*(\S+)$/m.exec(rustc)?.[1];
if (!host) throw new Error("Could not determine the Rust host target.");

const destinationDir = join("src-tauri", "binaries");
mkdirSync(destinationDir, { recursive: true });

if (process.argv.includes("--universal")) {
  // `tauri build --target universal-apple-darwin` compiles the app once per
  // architecture before it merges the two bundles. Every one of those passes
  // resolves the sidecar by its own target triple, and the merge pass asks for
  // the lipo-combined file under the universal triple. All three names must
  // exist, or the bundle fails with "resource path ... doesn't exist".
  if (process.platform !== "darwin") {
    throw new Error("A universal sidecar can only be built on macOS.");
  }
  const targets = ["aarch64-apple-darwin", "x86_64-apple-darwin"];
  const built = [];
  for (const target of targets) {
    execFileSync(
      "cargo",
      ["build", "--release", "-p", "snb-updater", "--target", target],
      { stdio: "inherit" },
    );
    const binary = join("target", target, "release", "snb-updater");
    copyFileSync(binary, join(destinationDir, `snb-updater-${target}`));
    built.push(binary);
  }
  const destination = join(destinationDir, "snb-updater-universal-apple-darwin");
  execFileSync("lipo", ["-create", "-output", destination, ...built], {
    stdio: "inherit",
  });
  console.log(`Per-architecture sidecars: snb-updater-{${targets.join(",")}}`);
  console.log(`Universal sidecar ready: ${destination}`);
} else {
  execFileSync("cargo", ["build", "--release", "-p", "snb-updater"], { stdio: "inherit" });
  const suffix = host.includes("windows") ? ".exe" : "";
  const source = join("target", "release", `snb-updater${suffix}`);
  const destination = join(destinationDir, `snb-updater-${host}${suffix}`);
  copyFileSync(source, destination);
  console.log(`Sidecar ready: ${destination}`);
}
