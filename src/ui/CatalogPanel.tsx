import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { IconClose } from "./Icons";
import type { CatalogHit, CatalogInstall, CatalogProviders, Lang } from "../types";

const KINDS = [
  { id: "mod", label: "mods" },
  { id: "shader", label: "shaders" },
  { id: "resourcepack", label: "resourcepacks" },
] as const;

type CatalogKind = (typeof KINDS)[number]["id"];
type CatalogSource = "modrinth" | "curseforge";

interface CatalogPanelProps {
  lang: Lang;
  t: (key: string) => string;
  providers: CatalogProviders;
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
 * In-launcher catalogue for Modrinth and CurseForge. Installation goes through
 * the Rust commands, which re-resolve the newest file for this instance's
 * Minecraft/NeoForge version, verify it and write it into the right folder.
 */
export function CatalogPanel({ lang, t, providers, onClose, onInstalled }: CatalogPanelProps) {
  const [kind, setKind] = useState<CatalogKind>("mod");
  const [source, setSource] = useState<CatalogSource>("modrinth");
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<CatalogHit[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [installing, setInstalling] = useState<string | null>(null);
  const [installed, setInstalled] = useState<Record<string, string>>({});
  const ticket = useRef(0);

  const run = async (nextSource: CatalogSource, nextKind: CatalogKind, nextQuery: string) => {
    const current = ++ticket.current;
    setLoading(true);
    setError(null);
    try {
      const found = await invoke<CatalogHit[]>("search_catalog", {
        source: nextSource,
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
    void run(source, kind, "");
    // A new source or kind always starts from the provider's popular list.
  }, [source, kind]);

  const install = async (hit: CatalogHit) => {
    const key = `${hit.source}-${hit.projectId}`;
    setInstalling(key);
    setError(null);
    try {
      const result = await invoke<CatalogInstall>("install_catalog_item", {
        source: hit.source,
        kind: hit.kind,
        projectId: hit.projectId,
      });
      setInstalled((current) => ({ ...current, [key]: result.fileName }));
      onInstalled(hit.kind);
    } catch (cause) {
      setError(humanError(cause));
    } finally {
      setInstalling(null);
    }
  };

  const friendly = (code: string) => {
    if (code === "catalog_source_unavailable") return t("catalogSourceUnavailable");
    if (code === "catalog_download_unavailable") return t("catalogUnavailable");
    return code;
  };

  return (
    <div className="library-layer" role="dialog" aria-modal="true" aria-label={t("discover")}>
      <div className="library-scrim" onClick={onClose} />
      <section className="library-panel">
        <header className="library-head">
          <div>
            <p className="menu-eyebrow">Modrinth · CurseForge</p>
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

        <div className="catalog-sources">
          <button
            type="button"
            className={`tab${source === "modrinth" ? " tab--active" : ""}`}
            onClick={() => setSource("modrinth")}
          >
            Modrinth
          </button>
          <button
            type="button"
            className={`tab${source === "curseforge" ? " tab--active" : ""}`}
            disabled={!providers.curseforge}
            title={providers.curseforge ? undefined : t("catalogSourceUnavailable")}
            onClick={() => setSource("curseforge")}
          >
            CurseForge
          </button>
          {!providers.curseforge && <span className="catalog-note">{t("catalogSourceUnavailable")}</span>}
        </div>

        <form
          className="catalog-search"
          onSubmit={(event) => {
            event.preventDefault();
            void run(source, kind, query);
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
        {kind === "mod" && <p className="catalog-note">{t("catalogAutoModpack")}</p>}
        {error && <p className="catalog-error">{friendly(error)}</p>}

        <div className="library-list">
          {!loading && hits.length === 0 && !error && <p className="library-empty">{t("catalogNoResults")}</p>}
          {hits.map((hit) => {
            const key = `${hit.source}-${hit.projectId}`;
            return (
              <div className="library-row" key={key}>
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
                    {hit.summary && <p className="row-description">{hit.summary}</p>}
                  </div>
                </div>
                <div className="row-actions">
                  <button
                    type="button"
                    className="text-link"
                    disabled={installing === key}
                    onClick={() => void install(hit)}
                  >
                    {installed[key] ? t("catalogInstalled") : installing === key ? t("catalogInstalling") : t("catalogInstall")}
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </section>
    </div>
  );
}
