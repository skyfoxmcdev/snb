import type { ReactNode } from "react";
import {
  IconArchive,
  IconChat,
  IconCompass,
  IconGear,
  IconGlobe,
  IconLayers,
  IconPackage,
  IconShield,
} from "./Icons";

interface IconRailProps {
  onSettings: () => void;
  onMods: () => void;
  onGuard: () => void;
  onCatalog: () => void;
  onContent: () => void;
  onBackups: () => void;
  onOpenUrl: (url: string) => void;
  links: { website?: string; discord?: string };
  labels: {
    navigation: string;
    settings: string;
    mods: string;
    guard: string;
    discover: string;
    content: string;
    backups: string;
    website: string;
    discord: string;
  };
}

export function IconRail({ onSettings, onMods, onGuard, onCatalog, onContent, onBackups, onOpenUrl, links, labels }: IconRailProps) {
  const community = [
    links.website ? { id: "website", label: labels.website, url: links.website, icon: <IconGlobe size={21} /> } : null,
    links.discord ? { id: "discord", label: labels.discord, url: links.discord, icon: <IconChat size={21} /> } : null,
  ].filter(Boolean) as { id: string; label: string; url: string; icon: ReactNode }[];

  return (
    <nav className="icon-rail" aria-label={labels.navigation}>
      <button type="button" className="rail-button" aria-label={labels.settings} title={labels.settings} onClick={onSettings}>
        <IconGear size={21} />
      </button>
      <button type="button" className="rail-button" aria-label={labels.mods} title={labels.mods} onClick={onMods}>
        <IconPackage size={21} />
      </button>
      <button type="button" className="rail-button" aria-label={labels.guard} title={labels.guard} onClick={onGuard}>
        <IconShield size={21} />
      </button>
      <button type="button" className="rail-button" aria-label={labels.discover} title={labels.discover} onClick={onCatalog}>
        <IconCompass size={21} />
      </button>
      <button type="button" className="rail-button" aria-label={labels.content} title={labels.content} onClick={onContent}>
        <IconLayers size={21} />
      </button>
      <button type="button" className="rail-button" aria-label={labels.backups} title={labels.backups} onClick={onBackups}>
        <IconArchive size={21} />
      </button>

      {community.map((item) => (
        <button
          type="button"
          className="rail-button"
          key={item.id}
          aria-label={item.label}
          title={item.label}
          onClick={() => onOpenUrl(item.url)}
        >
          {item.icon}
        </button>
      ))}
    </nav>
  );
}
