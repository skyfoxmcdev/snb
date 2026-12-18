import { createHash } from "node:crypto";
import { readFileSync, statSync, writeFileSync } from "node:fs";
import { basename, resolve } from "node:path";

const [, , installerArg, version, url, channel = "stable", platform = "windows-x86_64"] =
  process.argv;
if (!installerArg || !version || !url) {
  console.error(
    "Usage: node scripts/prepare-release.mjs <installer> <version> <https-url> [stable|beta] [windows-x86_64|macos-aarch64|macos-x86_64|linux-x86_64]",
  );
  process.exit(2);
}
if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error("Version must be valid semver.");
if (!/^https:\/\//.test(url)) throw new Error("Artifact URL must use HTTPS.");
if (!/^[a-z0-9]+-[a-z0-9_]+$/.test(platform)) {
  throw new Error(`Platform key must look like macos-aarch64: ${platform}`);
}
const installer = resolve(installerArg);
const bytes = readFileSync(installer);
const sha256 = createHash("sha256").update(bytes).digest("hex");
const manifestPath = resolve(
  channel === "beta"
    ? "repository/launcher/update-manifest-beta.json"
    : "repository/launcher/update-manifest.json",
);
let manifest;
try {
  manifest = JSON.parse(readFileSync(manifestPath, "utf8"));
} catch {
  manifest = {
    schemaVersion: 1,
    version,
    minimumVersion: version,
    mandatory: true,
    releasedAt: new Date().toISOString(),
    notes: { en: "Release notes", fr: "Notes de version" },
    platforms: {},
  };
}
// A new release starts with no platform entries. Keeping an entry from the
// previous version would publish a stale artifact under the new version
// number, and the update would install an older build that can never report
// the expected health marker: a permanent update loop.
const newVersion = manifest.version !== version;
manifest.version = version;
manifest.minimumVersion = manifest.minimumVersion || version;
manifest.mandatory = true;
manifest.releasedAt = new Date().toISOString();
manifest.platforms = newVersion ? {} : manifest.platforms || {};
// Re-running the same version for the same artifact (for example to fix its
// URL) must not drop a signature the owner already added: with a public key
// configured, a missing signature is a hard update failure for every client.
const previous = manifest.platforms[platform];
const signature =
  previous && previous.sha256 === sha256 ? previous.signature ?? null : null;
if (previous?.signature && previous.sha256 !== sha256) {
  console.warn(
    "The artifact bytes changed: its previous Ed25519 signature was dropped. Sign the new file and fill the signature field.",
  );
}
manifest.platforms[platform] = {
  url,
  sha256,
  size: statSync(installer).size,
  signature,
  fileName: basename(installer),
};
const expected = ["windows-x86_64", "macos-aarch64", "macos-x86_64", "linux-x86_64"];
const missing = expected.filter((key) => !manifest.platforms[key]);
if (missing.length) {
  console.warn(
    `Warning: no artifact yet for ${missing.join(", ")}. Do not commit a manifest version bump until every platform is published.`,
  );
}
writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`);
console.log(`Updated ${manifestPath}`);
if (newVersion) {
  console.log(
    "New version: previous platform entries were cleared; add one entry per platform.",
  );
}
console.log(`version=${version}`);
console.log(`platform=${platform}`);
console.log(`sha256=${sha256}`);
console.log(`size=${statSync(installer).size}`);
console.log("Add an Ed25519 signature manually if a public key is configured.");
