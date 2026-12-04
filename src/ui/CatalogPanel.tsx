import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { IconClose } from "./Icons";
import type { CatalogHit, CatalogInstall, CatalogVersion, Lang } from "../types";

const KINDS = [
  { id: "mod", label: "mods" },
  { id: "shader", label: "shaders" },
  { id: "resourcepack", label: "resourcepacks" },
] as const;

type CatalogKind = (typeof KINDS)[number]["id"];

interface CatalogPanelProps {
  lang: Lang;
  t: (key: string) => string;
  gameVersion: string;
  onClose: () => void;
  onInstalled: (kind: string) => void;
}

function humanError(cause: unknown): string {
  if (typeof cause === "string") return cause;
  if (cause && typeof cause === "object" && "code" in cause) return String((cause as { code: unknown }).code);
  return "unknown_error";
}

function compact(value: number, lang: Lang) {
  return new Intl.NumberFormat(lang === "fr" ? "fr-FR" : "en-GB", {
    notation: "compact",
    maximumFractionDigits: 1,
  }).format(value);
}

/**
 * In-launcher catalogue backed by Modrinth. Mods are listed across every
 * NeoForge version; the recommended build is highlighted and any build that
 * does not declare the instance's Minecraft version asks for confirmation
 * before it is installed. The Rust commands re-resolve the exact version,
 * verify the file and write it into the right folder.
 */
export function CatalogPanel({ lang, t, gameVersion, onClose, onInstalled }: CatalogPanelProps) {
  const [kind, setKind] = useState<CatalogKind>("mod");
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<CatalogHit[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [installing, setInstalling] = useState<string | null>(null);
  const [installed, setInstalled] = useState<Record<string, string>>({});
  const [versions, setVersions] = useState<Record<string, CatalogVersion[]>>({});
  const [versionsLoading, setVersionsLoading] = useState<string | null>(null);
  const [openProject, setOpenProject] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<{ hit: CatalogHit; version: CatalogVersion } | null>(null);
  const ticket = useRef(0);

  const run = async (nextKind: CatalogKind, nextQuery: string) => {
    const current = ++ticket.current;
    setLoading(true);
    setError(null);
    setConfirm(null);
    setOpenProject(null);
    setVersions({});
    try {
      const found = await invoke<CatalogHit[]>("search_catalog", {
        kind: nextKind,
        query: nextQuery,
        offset: 0,
      });
      if (ticket.current === current) setHits(found);
    } catch (cause) {
      if (ticket.current !== current) return;
      setHits([]);
      setError(humanError(cause));
    } finally {
      if (ticket.current === current) setLoading(false);
    }
  };

  useEffect(() => {
    void run(kind, "");
    // A new kind always starts from Modrinth's popular list.
  }, [kind]);

  const loadVersions = async (hit: CatalogHit): Promise<CatalogVersion[]> => {
    const cached = versions[hit.projectId];
    if (cached) return cached;
    setVersionsLoading(hit.projectId);
    setError(null);
    try {
      const found = await invoke<CatalogVersion[]>("catalog_versions", {
        kind: hit.kind,
        projectId: hit.projectId,
      });
      setVersions((current) => ({ ...current, [hit.projectId]: found }));
      return found;
    } catch (cause) {
      setError(humanError(cause));
      return [];
    } finally {
      setVersionsLoading(null);
    }
  };

  const installNow = async (hit: CatalogHit, version: CatalogVersion | undefined, allowIncompatible: boolean) => {
    const key = hit.projectId;
    setInstalling(key);
    setError(null);
    try {
      const result = await invoke<CatalogInstall>("install_catalog_item", {
        kind: hit.kind,
        projectId: hit.projectId,
        versionId: version?.id ?? null,
        allowIncompatible,
      });
      setInstalled((current) => ({ ...current, [key]: result.fileName }));
      setConfirm(null);
      onInstalled(hit.kind);
    } catch (cause) {
      setError(humanError(cause));
    } finally {
      setInstalling(null);
    }
  };

  /** Install the recommended build, asking first when it is not declared compatible. */
  const installRecommended = async (hit: CatalogHit) => {
    const list = await loadVersions(hit);
    const recommended = list.find((version) => version.recommended) ?? list[0];
    if (!recommended) {
      setError("catalog_file_missing");
      return;
    }
    if (!recommended.compatible) {
      setConfirm({ hit, version: recommended });
      return;
    }
    await installNow(hit, recommended, false);
  };

  const installVersion = async (hit: CatalogHit, version: CatalogVersion) => {
    if (!version.compatible) {
      setConfirm({ hit, version });
      return;
    }
    await installNow(hit, version, false);
  };

  const toggleVersions = (hit: CatalogHit) => {
    setConfirm(null);
    if (openProject === hit.projectId) {
      setOpenProject(null);
      return;
    }
    setOpenProject(hit.projectId);
    void loadVersions(hit);
  };

  const friendly = (code: string) => code;
  const warning = t("catalogIncompatibleWarning").replace("{version}", gameVersion);

  return (
    <div className="library-layer" role="dialog" aria-modal="true" aria-label={t("discover")}>
      <div className="library-scrim" onClick={onClose} />
      <section className="library-panel">
        <header className="library-head">
          <div>
            <p className="menu-eyebrow">Modrinth</p>
            <h2>{t("discover")}</h2>
          </div>
          <button type="button" className="ghost-button" onClick={onClose} aria-label={t("close")}>
            <IconClose size={18} />
          </button>
        </header>

        <div className="tab-row">
          {KINDS.map((entry) => (
            <button
              type="button"
              key={entry.id}
              className={`tab${kind === entry.id ? " tab--active" : ""}`}
              onClick={() => setKind(entry.id)}
            >
              {t(entry.label)}
            </button>
          ))}
        </div>

        <form
          className="catalog-search"
          onSubmit={(event) => {
            event.preventDefault();
            void run(kind, query);
          }}
        >
          <input
            type="search"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder={t("catalogSearchPlaceholder")}
            aria-label={t("catalogSearch")}
          />
          <button type="submit" className="solid-button" disabled={loading}>
            {loading ? t("catalogLoading") : t("catalogSearch")}
          </button>
        </form>

        <p className="library-hint">{t("catalogHint")}</p>
        {kind === "mod" && <p className="catalog-note">{t("catalogAllVersionsHint")}</p>}
        {kind === "mod" && <p className="catalog-note">{t("catalogAutoModpack")}</p>}
        {error && <p className="catalog-error">{friendly(error)}</p>}

        {confirm && (
          <div className="catalog-confirm" role="alertdialog" aria-label={t("catalogIncompatibleTitle")}>
            <div>
              <strong>{t("catalogIncompatibleTitle")}</strong>
              <p>
                {confirm.hit.name} · {confirm.version.versionNumber}
              </p>
              <p className="catalog-confirm-warning">{warning}</p>
            </div>
            <div className="row-actions">
              <button type="button" className="text-link" onClick={() => setConfirm(null)}>
                {t("cancel")}
              </button>
              <button
                type="button"
                className="text-link catalog-danger"
                disabled={installing === confirm.hit.projectId}
                onClick={() => void installNow(confirm.hit, confirm.version, true)}
              >
                {installing === confirm.hit.projectId ? t("catalogInstalling") : t("catalogInstallAnyway")}
              </button>
            </div>
          </div>
        )}

        <div className="library-list">
          {!loading && hits.length === 0 && !error && <p className="library-empty">{t("catalogNoResults")}</p>}
          {hits.map((hit) => {
            const key = hit.projectId;
            const listed = versions[key] ?? [];
            return (
              <div className="catalog-entry" key={key}>
                <div className="library-row">
                  <div className="row-identity">
                    {hit.iconUrl ? (
                      <img src={hit.iconUrl} alt="" loading="lazy" />
                    ) : (
                      <span className="catalog-icon" aria-hidden="true">
                        {hit.name.slice(0, 1).toUpperCase()}
                      </span>
                    )}
                    <div>
                      <strong>{hit.name}</strong>
                      <p>
                        {hit.author ? `${t("catalogBy")} ${hit.author} · ` : ""}
                        {compact(hit.downloads, lang)} {t("catalogDownloads")}
                      </p>
                      <p className="catalog-tags">
                        <span className={`catalog-badge${hit.compatible ? "" : " catalog-badge--warn"}`}>
                          {hit.compatible
                            ? `${t("catalogCompatible")} ${gameVersion}`
                            : t("catalogIncompatible")}
                        </span>
                        {hit.gameVersions.length > 0 && (
                          <span className="catalog-version-games">
                            {hit.gameVersions.slice(0, 6).join(" · ")}
                            {hit.gameVersions.length > 6 ? " …" : ""}
                          </span>
                        )}
                      </p>
                      {hit.summary && <p className="row-description">{hit.summary}</p>}
                    </div>
                  </div>
                  <div className="row-actions">
                    <button type="button" className="text-link" onClick={() => toggleVersions(hit)}>
                      {t("catalogVersions")}
                    </button>
                    <button
                      type="button"
                      className="text-link"
                      disabled={installing === key}
                      onClick={() => void installRecommended(hit)}
                    >
                      {installed[key]
                        ? t("catalogInstalled")
                        : installing === key
                          ? t("catalogInstalling")
                          : t("catalogInstall")}
                    </button>
                  </div>
                </div>
                {openProject === key && (
                  <div className="catalog-versions">
                    {versionsLoading === key && <p className="catalog-note">{t("catalogLoading")}</p>}
                    {versionsLoading !== key && listed.length === 0 && (
                      <p className="catalog-note">{t("catalogNoResults")}</p>
                    )}
                    {listed.map((version) => (
                      <div className="catalog-version-row" key={version.id}>
                        <div className="catalog-version-meta">
                          <strong>{version.versionNumber}</strong>
                          {version.recommended && <span className="catalog-badge">{t("catalogRecommended")}</span>}
                          {!version.compatible && (
                            <span className="catalog-badge catalog-badge--warn">{t("catalogIncompatible")}</span>
                          )}
                          <span className="catalog-version-games">
                            {version.gameVersions.slice(0, 5).join(" · ")}
                            {version.gameVersions.length > 5 ? " …" : ""}
                          </span>
                        </div>
                        <button
                          type="button"
                          className="text-link"
                          disabled={installing === key}
                          onClick={() => void installVersion(hit, version)}
                        >
                          {installing === key ? t("catalogInstalling") : t("catalogInstall")}
                        </button>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </section>
    </div>
  );
}
