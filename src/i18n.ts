import type { Lang, Localized } from "./types";

const fr: Record<string, string> = {
  play: "Jouer", install: "Installer", installing: "Installation…", launching: "Lancement…", launchingGame: "Lancement de Minecraft en cours…",
  online: "En ligne", offline: "Hors ligne", unknown: "Statut inconnu", maintenance: "Maintenance",
  settings: "Paramètres", mods: "Mods", backups: "Sauvegardes", diagnostics: "Diagnostic",
  welcome: "Bienvenue dans Sky & Beyond", intro: "Le ciel n'est qu'un début. Choisissez votre pseudo et votre dossier, le launcher prépare tout.",
  username: "Pseudo Minecraft", gameDir: "Dossier d'installation", choose: "Parcourir", begin: "Commencer l'installation",
  news: "Actualités", noNews: "Aucune actualité pour le moment.", server: "Serveur", players: "joueurs",
  ready: "Installation prête", notReady: "Installation requise", progress: "Progression de l'installation",
  cancel: "Annuler", addMods: "Ajouter des mods", remove: "Retirer", enable: "Activer", disable: "Désactiver",
  managed: "Géré par AutoModpack", noMods: "Aucun mod installé.", shaders: "Shaders", resourcepacks: "Packs de ressources",
  add: "Ajouter", openFolder: "Ouvrir le dossier", close: "Fermer", createBackup: "Créer une sauvegarde",
  restore: "Restaurer", noBackups: "Aucune sauvegarde.", restoreConfirm: "Restaurer cette sauvegarde ? Les mondes actuels seront remplacés (une sauvegarde de sécurité est créée).",
  exportDiag: "Exporter le diagnostic", copied: "Copié", refresh: "Actualiser le serveur",
  gameRunning: "Minecraft est en cours d'exécution.", fatal: "Une erreur est survenue.", installingShort: "Installation en cours…",
  loading: "Chargement…", profile: "Profil", repair: "Réparer", folder: "Dossier de jeu",
  updateAvailable: "Mise à jour disponible", mandatoryUpdate: "Mise à jour obligatoire", serverEyebrow: "Serveur Minecraft",
  updateTitle: "Mise à jour requise", updateBody: "Une mise à jour obligatoire du launcher doit être installée avant de continuer.",
  updateBlocked: "Impossible de vérifier la mise à jour. Le launcher ne peut pas continuer sans vérification.",
  installUpdate: "Installer la mise à jour", retryUpdate: "Réessayer", updateProgress: "Téléchargement de la mise à jour",
  updatedTo: "Launcher mis à jour vers", openLogs: "Ouvrir les logs", inGame: "En jeu", account: "Compte", mojang: "Statut Mojang", status: "Statut",
  serverDetails: "Détails du serveur", latency: "Latence", playersLabel: "Joueurs", checkedAt: "Vérifié",
  notices: "Notifications", serverOfflineHint: "Minecraft s'ouvrira au menu principal.",
  step_prepare: "Préparation", step_java: "Java", step_minecraft: "Minecraft", step_libraries: "Bibliothèques",
  step_assets: "Ressources", step_neoforge: "NeoForge", step_automodpack: "AutoModpack", step_instance: "Instance",
  step_server: "Serveur", step_verify: "Vérification", pending: "En attente", running: "En cours", done: "Terminé",
  datapacks: "Datapacks", worlds: "Mondes", copyDiag: "Copier le résumé", noWorlds: "Aucun monde pour le moment. Lancez Minecraft une fois pour créer un monde.",
  addDatapack: "Ajouter un datapack", worldMissing: "Choisissez d'abord un monde.",
  warning: "Avertissement", failed: "Échec", onboard_username: "Choisissez un pseudo (3 à 16 caractères).",
  serverHint: "Minecraft s'ouvrira au menu principal. La connexion au serveur reste manuelle.",
  back: "Retour", error_install: "L'installation n'est pas terminée. Corrigez l'erreur puis réessayez.",
  modsHint: "Glissez vos fichiers .jar ou utilisez le sélecteur. Les fichiers AutoModpack sont protégés.",
  manageMods: "Gérer les mods", content: "Contenu", library: "Bibliothèque",
  discover: "Découvrir", catalogHint: "Parcourez Modrinth et installez directement dans ce launcher. Les fichiers sont vérifiés (taille et empreinte) avant l'installation.",
  catalogSearchPlaceholder: "Rechercher un mod, un shader, un pack…", catalogSearch: "Rechercher",
  catalogNoResults: "Aucun résultat. Essayez un autre terme ou une autre source.", catalogLoading: "Chargement…",
  catalogInstall: "Installer", catalogInstalling: "Installation…", catalogInstalled: "Installé",
  catalogBy: "par", catalogDownloads: "téléchargements",
  catalogVersions: "Versions", catalogRecommended: "Recommandée", catalogCompatible: "Compatible",
  catalogIncompatible: "Compatibilité non garantie", catalogIncompatibleTitle: "Version peut-être incompatible",
  catalogIncompatibleWarning: "Ce mod n'est pas déclaré compatible avec Minecraft {version}. Il peut ne pas fonctionner ou empêcher le jeu de démarrer.",
  catalogInstallAnyway: "Installer quand même",
  catalogAllVersionsHint: "Toutes les versions NeoForge sont affichées, pas seulement celles publiées pour Minecraft 1.21.1 : la version recommandée est mise en avant et une version non déclarée compatible demande une confirmation.",
  step_distant_horizons: "Données Distant Horizons",
  catalogAutoModpack: "AutoModpack synchronise les mods du serveur : un mod ajouté à la main peut être retiré au prochain lancement.",
  guard: "Protection", guardEyebrow: "Intégrité du client", guardTitle: "Bouclier Sky & Beyond",
  guardLoading: "Analyse de l'instance…", guardScanning: "Analyse…", guardRescan: "Relancer l'analyse",
  guardStatusClean: "Aucune anomalie", guardStatusWarnings: "Points d'attention",
  guardStatusViolations: "Éléments non conformes", guardStatusBlocked: "Lancement bloqué",
  guardScore: "Score", guardRules: "Règles", guardPolicy: "Politique",
  guardPolicy_monitor: "Surveillance seule", guardPolicy_block: "Blocage", guardPolicy_quarantine: "Quarantaine automatique",
  guardMods: "mods", guardDisabled: "désactivés", guardPacks: "packs", guardShaders: "shaders",
  guardTrusted: "approuvés", guardUnverified: "non vérifiés",
  guardNoFindings: "Aucune détection : l'instance est conforme.",
  guardQuarantine: "Mettre en quarantaine", guardQuarantineTitle: "Quarantaine", guardRestore: "Restaurer",
  guardExport: "Exporter", guardCopy: "Copier", guardCopied: "Rapport copié dans le presse-papiers.",
  guardExported: "Rapport exporté.", guardQuarantined: "Les fichiers signalés ont été mis en quarantaine.",
  guardRestored: "Fichier restauré.", guardHistory: "Historique",
  guardHistoryStatus_clean: "propre", guardHistoryStatus_warnings: "attention", guardHistoryStatus_violations: "violations",
  guardBlocked: "Lancement bloqué : des éléments non conformes ont été détectés.", guardOpen: "Voir le rapport",
  guardAlert: "Mods suspects détectés pendant la partie", guardAlertOpen: "Voir",
  guardSeverity_low: "faible", guardSeverity_medium: "moyen", guardSeverity_high: "élevé", guardSeverity_critical: "critique",
  guardCat_movement: "déplacement", guardCat_xray: "X-Ray", guardCat_combat: "combat",
  guardCat_automation: "automatisation", guardCat_visual: "visuel", guardCat_client: "client de triche",
  guardCat_integrity: "intégrité", guardCat_server: "règle serveur", guardCat_exploit: "exploit", guardCat_unknown: "inconnu",
  guardFinding_mod_modified_title: "Modifié depuis l'installation",
  guardFinding_mod_modified_detail: "Ce fichier ne correspond plus à l'empreinte enregistrée par le launcher.",
  guardFinding_unverified_mod_title: "Mod non vérifié",
  guardFinding_unverified_mod_detail: "Ce mod n'a pas été installé par le launcher et n'est pas dans la liste approuvée.",
  guardFinding_matched_rule_mod_detail: "Signature connue détectée dans ce fichier.",
  guardFinding_matched_rule_pack_detail: "Ce pack correspond à une signature connue.",
  guardFinding_xray_textures_title: "Textures de base transparentes (X-Ray)",
  guardFinding_xray_textures_detail: "Ces textures rendent les blocs opaques transparents : {evidence}.",
  guardFinding_unsafe_jvm_argument_title: "Argument de lancement non sûr",
  guardFinding_unsafe_jvm_argument_detail: "Cet argument peut charger du code arbitraire hors du dossier des mods.",
  guardRule_builtin_xray_pack: "Pack de ressources X-Ray",
  guardRule_builtin_fullbright_pack: "Pack Fullbright / vision nocturne",
  guardRule_builtin_xray_shader: "Shader transparent",
  guardRule_builtin_fullbright_shader: "Shader Fullbright",
  guardRule_builtin_cheatmenu: "Menu de triche",
  guardRule_builtin_worlddownloader: "Téléchargeur de monde",
  guardRule_builtin_autoclicker: "Auto-cliqueur",
  guardRule_builtin_seedcracker: "Craqueur de graines",
  guardRule_server_banned_name: "Banni par le serveur",
  guardRule_server_banned_mod: "ID de mod banni",
  guardRule_server_banned_hash: "Empreinte de fichier bannie",

  windowTitle: "Lanceur Sky & Beyond", settingsWindowTitle: "Paramètres — Sky & Beyond",
  quickNavigation: "Navigation rapide", website: "Site web", discord: "Discord",
  minimize: "Réduire", maximize: "Agrandir", playerFallback: "Joueur",
  launcherVersionLabel: "Lanceur {version}", closeNews: "Fermer les actualités",
  readMore: "Lire la suite", learnMore: "En savoir plus", directoryEntry: "Dossier",
  mojangOperational: "Opérationnel", mojangDegraded: "Dégradé", mojangUnavailable: "Indisponible", mojangUnknown: "Inconnu",

  title: "Paramètres", navProfile: "Profil", navLauncher: "Lanceur", navJava: "Java",
  navPerformance: "Performance", navDisplay: "Affichage", navBackups: "Sauvegardes",
  navFolders: "Dossiers", navAbout: "À propos",
  profileLede: "Votre identité de jeu.",
  offlineProfile: "Profil hors ligne. Aucun compte Microsoft n'est utilisé.",
  javaPath: "Chemin de Java 21", autoJava: "Télécharger Java 21 automatiquement s'il manque",
  javaAutoPlaceholder: "automatique (Java {version})",
  memory: "Mémoire", min: "RAM minimale (Mo)", max: "RAM maximale (Mo)", memoryRange: "{min} – {max} Mo",
  resolution: "Résolution", fullscreen: "Plein écran", args: "Arguments de lancement",
  jvm: "Arguments JVM supplémentaires", game: "Arguments Minecraft supplémentaires",
  language: "Langue", languageHint: "La langue choisie s'applique tout de suite à cette fenêtre. Enregistrez pour l'appliquer au launcher.",
  systemLanguage: "Langue du système", theme: "Thème", dark: "Sombre", light: "Clair", system: "Système",
  french: "Français", english: "English", launcher: "Lanceur",
  autoBackup: "Sauvegarde automatique", interval: "Intervalle (heures)",
  retention: "Nombre de sauvegardes conservées", folders: "Dossiers",
  gameFolder: "Ouvrir le dossier du jeu", modsFolder: "Ouvrir le dossier des mods",
  logs: "Ouvrir les logs", shadersFolder: "Ouvrir le dossier des shaders",
  packsFolder: "Ouvrir le dossier des packs de ressources", worldsFolder: "Ouvrir le dossier des mondes",
  save: "Enregistrer", saved: "Préférences enregistrées.",
  usernameConfirm: "Changer de pseudo redémarre le profil Minecraft hors ligne. Confirmer ?",
  javaWarn: "Les arguments personnalisés peuvent empêcher le jeu de démarrer. Ne modifiez que si vous savez ce que vous faites.",
  repairProgress: "Réparation en cours", repairDone: "Réparation terminée. Redémarrez le launcher si nécessaire.",
  ledeLauncher: "Langue, thème et dossier d'installation.",
  ledeJava: "Le runtime Java 21 utilisé pour lancer Minecraft.",
  ledePerformance: "Mémoire allouée et arguments de la JVM.",
  ledeDisplay: "Fenêtre du jeu et arguments Minecraft.",
  ledeBackups: "Sauvegardes automatiques des mondes.",
  ledeFolders: "Accès direct aux dossiers de l'instance.",
  ledeAbout: "Versions installées et réparation.",
  dhTitle: "Données Distant Horizons",
  dhHint: "Télécharge à nouveau la carte Distant Horizons du serveur et remplace tous les fichiers locaux trouvés.",
  dhButton: "Forcer le téléchargement", dhBusy: "Téléchargement…",
  dhDownloading: "Téléchargement…", dhInstalling: "Installation…",
  dhDone: "Données Distant Horizons installées",
};

const en: Record<string, string> = {
  play: "Play", install: "Install", installing: "Installing…", launching: "Launching…", launchingGame: "Starting Minecraft…",
  online: "Online", offline: "Offline", unknown: "Status unknown", maintenance: "Maintenance",
  settings: "Settings", mods: "Mods", backups: "Backups", diagnostics: "Diagnostics",
  welcome: "Welcome to Sky & Beyond", intro: "The sky is only the beginning. Choose a username and folder; the launcher does the rest.",
  username: "Minecraft username", gameDir: "Installation folder", choose: "Browse", begin: "Begin installation",
  news: "News", noNews: "No news right now.", server: "Server", players: "players",
  ready: "Installation ready", notReady: "Installation required", progress: "Installation progress",
  cancel: "Cancel", addMods: "Add mods", remove: "Remove", enable: "Enable", disable: "Disable",
  managed: "Managed by AutoModpack", noMods: "No mods installed.", shaders: "Shaders", resourcepacks: "Resource packs",
  add: "Add", openFolder: "Open folder", close: "Close", createBackup: "Create backup",
  restore: "Restore", noBackups: "No backups yet.", restoreConfirm: "Restore this backup? Current worlds will be replaced (a safety backup is created first).",
  exportDiag: "Export diagnostics", copied: "Copied", refresh: "Refresh server",
  gameRunning: "Minecraft is running.", fatal: "Something went wrong.", installingShort: "Installing…",
  loading: "Loading…", profile: "Profile", repair: "Repair", folder: "Game folder",
  updateAvailable: "Update available", mandatoryUpdate: "Mandatory update", serverEyebrow: "Minecraft server",
  updateTitle: "Update required", updateBody: "A mandatory launcher update must be installed before you can continue.",
  updateBlocked: "The launcher could not verify the update. It cannot continue without verification.",
  installUpdate: "Install update", retryUpdate: "Retry", updateProgress: "Downloading update",
  updatedTo: "Launcher updated to", openLogs: "Open logs", inGame: "In game", account: "Account", mojang: "Mojang status", status: "Status",
  serverDetails: "Server details", latency: "Latency", playersLabel: "Players", checkedAt: "Checked",
  notices: "Notices", serverOfflineHint: "Minecraft opens at the main menu.",
  step_prepare: "Preparation", step_java: "Java", step_minecraft: "Minecraft", step_libraries: "Libraries",
  step_assets: "Assets", step_neoforge: "NeoForge", step_automodpack: "AutoModpack", step_instance: "Instance",
  step_server: "Server", step_verify: "Verification", pending: "Pending", running: "Running", done: "Done",
  datapacks: "Datapacks", worlds: "Worlds", copyDiag: "Copy summary", noWorlds: "No worlds yet. Launch Minecraft once to create a world.",
  addDatapack: "Add datapack", worldMissing: "Choose a world first.",
  warning: "Warning", failed: "Failed", onboard_username: "Choose a username (3–16 characters).",
  serverHint: "Minecraft opens at the main menu. Joining the server stays manual.",
  back: "Back", error_install: "Installation is not complete. Fix the error and try again.",
  modsHint: "Drop .jar files or use the picker. AutoModpack files are protected.",
  manageMods: "Manage mods", content: "Content", library: "Library",
  discover: "Discover", catalogHint: "Browse Modrinth and install without leaving the launcher. Every file is verified (size and checksum) before installation.",
  catalogSearchPlaceholder: "Search a mod, shader, pack…", catalogSearch: "Search",
  catalogNoResults: "No results. Try another term or source.", catalogLoading: "Loading…",
  catalogInstall: "Install", catalogInstalling: "Installing…", catalogInstalled: "Installed",
  catalogBy: "by", catalogDownloads: "downloads",
  catalogVersions: "Versions", catalogRecommended: "Recommended", catalogCompatible: "Compatible with",
  catalogIncompatible: "Compatibility not guaranteed", catalogIncompatibleTitle: "Possibly incompatible version",
  catalogIncompatibleWarning: "This mod is not declared compatible with Minecraft {version}. It may not work or may prevent the game from starting.",
  catalogInstallAnyway: "Install anyway",
  catalogAllVersionsHint: "Every NeoForge version is listed, not only builds published for Minecraft 1.21.1: the recommended build is highlighted, and a build that does not declare this version asks for confirmation.",
  step_distant_horizons: "Distant Horizons data",
  catalogAutoModpack: "AutoModpack synchronises the server's mods: a manually added mod may be removed on the next launch.",
  guard: "Guard", guardEyebrow: "Client integrity", guardTitle: "Sky & Beyond Shield",
  guardLoading: "Scanning the instance…", guardScanning: "Scanning…", guardRescan: "Scan again",
  guardStatusClean: "No anomaly", guardStatusWarnings: "Points of attention",
  guardStatusViolations: "Non-compliant items", guardStatusBlocked: "Launch blocked",
  guardScore: "Score", guardRules: "Rules", guardPolicy: "Policy",
  guardPolicy_monitor: "Monitor only", guardPolicy_block: "Block", guardPolicy_quarantine: "Automatic quarantine",
  guardMods: "mods", guardDisabled: "disabled", guardPacks: "packs", guardShaders: "shaders",
  guardTrusted: "trusted", guardUnverified: "unverified",
  guardNoFindings: "Nothing detected: the instance is compliant.",
  guardQuarantine: "Quarantine", guardQuarantineTitle: "Quarantine", guardRestore: "Restore",
  guardExport: "Export", guardCopy: "Copy", guardCopied: "Report copied to the clipboard.",
  guardExported: "Report exported.", guardQuarantined: "The flagged files were quarantined.",
  guardRestored: "File restored.", guardHistory: "History",
  guardHistoryStatus_clean: "clean", guardHistoryStatus_warnings: "warnings", guardHistoryStatus_violations: "violations",
  guardBlocked: "Launch blocked: non-compliant items were detected.", guardOpen: "View the report",
  guardAlert: "Suspicious mods detected while playing", guardAlertOpen: "View",
  guardSeverity_low: "low", guardSeverity_medium: "medium", guardSeverity_high: "high", guardSeverity_critical: "critical",
  guardCat_movement: "movement", guardCat_xray: "X-Ray", guardCat_combat: "combat",
  guardCat_automation: "automation", guardCat_visual: "visual", guardCat_client: "cheat client",
  guardCat_integrity: "integrity", guardCat_server: "server rule", guardCat_exploit: "exploit", guardCat_unknown: "unknown",
  guardFinding_mod_modified_title: "Modified since installation",
  guardFinding_mod_modified_detail: "This file no longer matches the checksum recorded by the launcher.",
  guardFinding_unverified_mod_title: "Unverified mod",
  guardFinding_unverified_mod_detail: "This mod was not installed by the launcher and is not on the approved list.",
  guardFinding_matched_rule_mod_detail: "A known signature was detected in this file.",
  guardFinding_matched_rule_pack_detail: "This pack matches a known signature.",
  guardFinding_xray_textures_title: "Transparent base textures (X-Ray)",
  guardFinding_xray_textures_detail: "These textures make opaque blocks transparent: {evidence}.",
  guardFinding_unsafe_jvm_argument_title: "Unsafe launch argument",
  guardFinding_unsafe_jvm_argument_detail: "This argument can load arbitrary code from outside the mods folder.",
  guardRule_builtin_xray_pack: "X-Ray resource pack",
  guardRule_builtin_fullbright_pack: "Fullbright / Night vision pack",
  guardRule_builtin_xray_shader: "See-through shader",
  guardRule_builtin_fullbright_shader: "Fullbright shader",
  guardRule_builtin_cheatmenu: "Cheat menu",
  guardRule_builtin_worlddownloader: "World Downloader",
  guardRule_builtin_autoclicker: "Auto Clicker",
  guardRule_builtin_seedcracker: "Seed Cracker",
  guardRule_server_banned_name: "Banned by the server",
  guardRule_server_banned_mod: "Banned mod id",
  guardRule_server_banned_hash: "Banned file hash",

  windowTitle: "Sky & Beyond Launcher", settingsWindowTitle: "Settings — Sky & Beyond",
  quickNavigation: "Quick navigation", website: "Website", discord: "Discord",
  minimize: "Minimize", maximize: "Maximize", playerFallback: "Player",
  launcherVersionLabel: "Launcher {version}", closeNews: "Close news",
  readMore: "Read more", learnMore: "Learn more", directoryEntry: "Folder",
  mojangOperational: "Operational", mojangDegraded: "Degraded", mojangUnavailable: "Unavailable", mojangUnknown: "Unknown",

  title: "Settings", navProfile: "Profile", navLauncher: "Launcher", navJava: "Java",
  navPerformance: "Performance", navDisplay: "Display", navBackups: "Backups",
  navFolders: "Folders", navAbout: "About",
  profileLede: "Your in-game identity.",
  offlineProfile: "Offline profile. No Microsoft account is used.",
  javaPath: "Java 21 path", autoJava: "Automatically download Java 21 if missing",
  javaAutoPlaceholder: "auto (Java {version})",
  memory: "Memory", min: "Minimum RAM (MB)", max: "Maximum RAM (MB)", memoryRange: "{min} – {max} MB",
  resolution: "Resolution", fullscreen: "Fullscreen", args: "Launch arguments",
  jvm: "Extra JVM arguments", game: "Extra Minecraft arguments",
  language: "Language", languageHint: "The selected language applies to this window immediately. Save to apply it to the launcher.",
  systemLanguage: "System language", theme: "Theme", dark: "Dark", light: "Light", system: "System",
  french: "Français", english: "English", launcher: "Launcher",
  autoBackup: "Automatic backups", interval: "Interval (hours)",
  retention: "Number of backups to keep", folders: "Folders",
  gameFolder: "Open game folder", modsFolder: "Open mods folder",
  logs: "Open logs", shadersFolder: "Open shaders folder",
  packsFolder: "Open resource packs folder", worldsFolder: "Open worlds folder",
  save: "Save", saved: "Preferences saved.",
  usernameConfirm: "Changing your username restarts the offline Minecraft profile. Continue?",
  javaWarn: "Custom arguments can prevent the game from starting. Only change these if you know what you are doing.",
  repairProgress: "Repair in progress", repairDone: "Repair finished. Restart the launcher if needed.",
  ledeLauncher: "Language, theme and installation folder.",
  ledeJava: "The Java 21 runtime used to start Minecraft.",
  ledePerformance: "Allocated memory and JVM arguments.",
  ledeDisplay: "Game window and Minecraft arguments.",
  ledeBackups: "Automatic world backups.",
  ledeFolders: "Direct access to the instance folders.",
  ledeAbout: "Installed versions and repair.",
  dhTitle: "Distant Horizons data",
  dhHint: "Download the server's Distant Horizons map again and replace every local file found.",
  dhButton: "Force download", dhBusy: "Downloading…",
  dhDownloading: "Downloading…", dhInstalling: "Installing…",
  dhDone: "Distant Horizons data installed",
};

type ErrorCopy = { fr: string; en: string };

// Every user-facing error code returned by the Rust backend, plus errors raised
// by the frontend itself. Templates may contain `{param}` placeholders that are
// filled from UserError.params.
const errors: Record<string, ErrorCopy> = {
  unknown_error: { fr: "Une erreur inconnue est survenue.", en: "An unknown error occurred." },
  clipboard_unavailable: { fr: "Le presse-papiers est indisponible.", en: "The clipboard is unavailable." },
  some_mods_skipped: { fr: "Certains mods n'ont pas été ajoutés (fichier déjà présent ou invalide).", en: "Some mods were not added (file already present or invalid)." },
  activity_in_progress: { fr: "Une partie ou une installation est déjà en cours.", en: "A game or installation is already in progress." },
  anticheat_blocked: { fr: "Lancement bloqué : le bouclier a détecté des éléments non conformes.", en: "Launch blocked: the guard detected non-compliant items." },
  arguments_invalid: { fr: "Les arguments de lancement contiennent un caractère interdit.", en: "The launch arguments contain a forbidden character." },
  arguments_too_long: { fr: "Les arguments de lancement sont trop longs (4000 caractères maximum).", en: "The launch arguments are too long (4000 characters maximum)." },
  asset_index_invalid: { fr: "L'index des ressources Minecraft est invalide.", en: "The Minecraft asset index is invalid." },
  asset_index_missing: { fr: "L'index des ressources Minecraft est introuvable.", en: "The Minecraft asset index is missing." },
  automodpack_invalid: { fr: "Le fichier AutoModpack est invalide.", en: "The AutoModpack file is invalid." },
  automodpack_protected: { fr: "Ce fichier est géré par AutoModpack et ne peut pas être modifié.", en: "This file is managed by AutoModpack and cannot be changed." },
  backup_failed: { fr: "La sauvegarde a échoué.", en: "The backup failed." },
  backup_interval_invalid: { fr: "L'intervalle de sauvegarde doit être compris entre 1 et 720 heures.", en: "The backup interval must be between 1 and 720 hours." },
  backup_invalid: { fr: "La sauvegarde est invalide ou endommagée.", en: "The backup is invalid or damaged." },
  backup_not_found: { fr: "La sauvegarde est introuvable.", en: "The backup was not found." },
  backup_retention_invalid: { fr: "Le nombre de sauvegardes à conserver doit être compris entre 1 et 50.", en: "The number of backups to keep must be between 1 and 50." },
  cancelled: { fr: "Opération annulée.", en: "Operation cancelled." },
  catalog_download_untrusted: { fr: "Le fichier du catalogue vient d'une source non fiable.", en: "The catalogue file comes from an untrusted source." },
  catalog_failed: { fr: "L'opération sur le catalogue Modrinth a échoué.", en: "The Modrinth catalogue operation failed." },
  catalog_file_invalid: { fr: "Le fichier du catalogue est invalide.", en: "The catalogue file is invalid." },
  catalog_file_missing: { fr: "Le fichier du catalogue est introuvable.", en: "The catalogue file is missing." },
  catalog_file_too_large: { fr: "Le fichier du catalogue est trop volumineux.", en: "The catalogue file is too large." },
  catalog_kind_invalid: { fr: "Ce type de contenu n'est pas pris en charge.", en: "This content type is not supported." },
  catalog_project_invalid: { fr: "Ce projet Modrinth est invalide.", en: "This Modrinth project is invalid." },
  catalog_response_invalid: { fr: "La réponse de Modrinth est invalide.", en: "The Modrinth response is invalid." },
  catalog_url_invalid: { fr: "L'adresse du catalogue est invalide.", en: "The catalogue address is invalid." },
  catalog_version_incompatible: { fr: "Cette version n'est pas compatible avec cette installation.", en: "This version is not compatible with this installation." },
  catalog_version_invalid: { fr: "Cette version du catalogue est invalide.", en: "This catalogue version is invalid." },
  catalog_version_loader_mismatch: { fr: "Cette version n'est pas prévue pour NeoForge.", en: "This version is not built for NeoForge." },
  catalog_version_missing: { fr: "La version demandée est introuvable.", en: "The requested version was not found." },
  checksum_mismatch: { fr: "L'empreinte du fichier téléchargé ne correspond pas.", en: "The downloaded file checksum does not match." },
  client_metadata_missing: { fr: "Les métadonnées du client Minecraft sont introuvables.", en: "The Minecraft client metadata is missing." },
  config_schema_unsupported: { fr: "La configuration utilise une version non prise en charge.", en: "The configuration uses an unsupported version." },
  confirmation_required: { fr: "Une confirmation est nécessaire avant cette action.", en: "Confirmation is required before this action." },
  content_kind_invalid: { fr: "Ce type de contenu est invalide.", en: "This content type is invalid." },
  content_missing: { fr: "Ce contenu est introuvable.", en: "This content was not found." },
  disk_full: { fr: "Le disque est plein.", en: "The disk is full." },
  disk_space_unavailable: { fr: "Impossible de vérifier l'espace disque disponible.", en: "The available disk space could not be checked." },
  distant_horizons_archive_invalid: { fr: "L'archive Distant Horizons est invalide.", en: "The Distant Horizons archive is invalid." },
  distant_horizons_archive_too_large: { fr: "L'archive Distant Horizons est trop volumineuse.", en: "The Distant Horizons archive is too large." },
  distant_horizons_archive_unsafe: { fr: "L'archive Distant Horizons contient un chemin non sûr.", en: "The Distant Horizons archive contains an unsafe path." },
  distant_horizons_checksum_missing: { fr: "L'empreinte de l'archive Distant Horizons est manquante.", en: "The Distant Horizons archive checksum is missing." },
  distant_horizons_target_invalid: { fr: "Le dossier de destination Distant Horizons est invalide.", en: "The Distant Horizons destination folder is invalid." },
  distant_horizons_unconfigured: { fr: "Les données Distant Horizons ne sont pas configurées.", en: "Distant Horizons data is not configured." },
  distant_horizons_busy: { fr: "Un téléchargement des données Distant Horizons est déjà en cours.", en: "A Distant Horizons data download is already in progress." },
  distant_horizons_failed: { fr: "Le téléchargement des données Distant Horizons a échoué.", en: "The Distant Horizons data download failed." },
  distant_horizons_unavailable: { fr: "Les données Distant Horizons du serveur sont indisponibles.", en: "The server's Distant Horizons data is unavailable." },
  download_failed: { fr: "Le téléchargement a échoué.", en: "The download failed." },
  download_incomplete: { fr: "Le téléchargement est incomplet.", en: "The download is incomplete." },
  download_resume_failed: { fr: "Impossible de reprendre le téléchargement.", en: "The download could not be resumed." },
  endpoint_host_invalid: { fr: "Le nom d'hôte du serveur est invalide.", en: "The server host name is invalid." },
  endpoint_ip_literal: { fr: "L'adresse IP du serveur est refusée.", en: "The server IP address is not accepted." },
  endpoint_port_invalid: { fr: "Le port du serveur est invalide.", en: "The server port is invalid." },
  endpoint_private_host: { fr: "Le serveur pointe vers une adresse privée.", en: "The server points to a private address." },
  export_cancelled: { fr: "L'export a été annulé.", en: "The export was cancelled." },
  export_failed: { fr: "L'export a échoué.", en: "The export failed." },
  file_error: { fr: "Erreur de fichier.", en: "File error." },
  file_not_found: { fr: "Fichier introuvable.", en: "File not found." },
  file_too_large: { fr: "Le fichier est trop volumineux.", en: "The file is too large." },
  folder_kind_invalid: { fr: "Ce dossier n'est pas pris en charge.", en: "This folder type is not supported." },
  game_dir_is_vanilla: { fr: "Le dossier du jeu ne doit pas être le dossier .minecraft vanilla.", en: "The game folder must not be the vanilla .minecraft folder." },
  game_dir_missing: { fr: "Le dossier du jeu est introuvable.", en: "The game folder is missing." },
  game_dir_not_absolute: { fr: "Le dossier du jeu doit être un chemin absolu.", en: "The game folder must be an absolute path." },
  game_running: { fr: "Minecraft est en cours d'exécution.", en: "Minecraft is running." },
  game_start_failed: { fr: "Impossible de démarrer Minecraft.", en: "Minecraft could not be started." },
  guard_failed: { fr: "L'analyse du bouclier a échoué.", en: "The guard scan failed." },
  installation_failed: { fr: "L'installation a échoué.", en: "The installation failed." },
  installation_in_progress: { fr: "Une installation est déjà en cours.", en: "An installation is already in progress." },
  installation_incomplete: { fr: "L'installation n'est pas terminée.", en: "The installation is not complete." },
  installation_not_ready: { fr: "L'installation n'est pas prête.", en: "The installation is not ready." },
  invalid_file_name: { fr: "Le nom du fichier est invalide.", en: "The file name is invalid." },
  invalid_nbt: { fr: "Le fichier NBT est invalide.", en: "The NBT file is invalid." },
  invalid_packet: { fr: "Le paquet réseau est invalide.", en: "The network packet is invalid." },
  invalid_url: { fr: "L'adresse est invalide.", en: "The address is invalid." },
  invalid_world_name: { fr: "Le nom du monde est invalide.", en: "The world name is invalid." },
  java_download_invalid: { fr: "Le fichier Java téléchargé est invalide.", en: "The downloaded Java file is invalid." },
  java_download_unavailable: { fr: "Java 21 n'est pas disponible au téléchargement.", en: "Java 21 is not available for download." },
  java_invalid: { fr: "Java est invalide ou illisible.", en: "Java is invalid or unreadable." },
  java_missing: { fr: "Java 21 est introuvable.", en: "Java 21 is missing." },
  java_path_invalid: { fr: "Le chemin de Java est invalide.", en: "The Java path is invalid." },
  java_path_not_absolute: { fr: "Le chemin de Java doit être un chemin absolu.", en: "The Java path must be an absolute path." },
  java_version_mismatch: { fr: "La version de Java ne correspond pas à Java 21.", en: "The Java version does not match Java 21." },
  language_unsupported: { fr: "Cette langue n'est pas prise en charge.", en: "This language is not supported." },
  launch_arguments_missing: { fr: "Les arguments de lancement Minecraft sont introuvables.", en: "The Minecraft launch arguments are missing." },
  library_install_failed: { fr: "L'installation d'une bibliothèque a échoué.", en: "A library installation failed." },
  memory_exceeds_system: { fr: "La mémoire demandée dépasse la mémoire de l'ordinateur ({availableMb} Mo).", en: "The requested memory exceeds the computer's memory ({availableMb} MB)." },
  memory_max_below_min: { fr: "La mémoire maximale doit être supérieure ou égale à la mémoire minimale.", en: "Maximum memory must be greater than or equal to minimum memory." },
  memory_max_too_high: { fr: "La mémoire maximale ne peut pas dépasser {maxMb} Mo.", en: "Maximum memory cannot exceed {maxMb} MB." },
  memory_min_too_low: { fr: "La mémoire minimale doit être au moins {minMb} Mo.", en: "Minimum memory must be at least {minMb} MB." },
  metadata_checksum_mismatch: { fr: "L'empreinte des métadonnées ne correspond pas.", en: "The metadata checksum does not match." },
  mod_exists: { fr: "Un fichier du même nom existe déjà.", en: "A file with the same name already exists." },
  mod_invalid: { fr: "Le fichier du mod est invalide.", en: "The mod file is invalid." },
  mod_missing: { fr: "Le mod est introuvable.", en: "The mod was not found." },
  neoforge_checksum_unavailable: { fr: "L'empreinte de NeoForge est indisponible.", en: "The NeoForge checksum is unavailable." },
  neoforge_install_failed: { fr: "L'installation de NeoForge a échoué.", en: "The NeoForge installation failed." },
  neoforge_profile_invalid: { fr: "Le profil NeoForge est invalide.", en: "The NeoForge profile is invalid." },
  network_error: { fr: "Erreur réseau. Vérifiez votre connexion.", en: "Network error. Check your connection." },
  open_failed: { fr: "Impossible d'ouvrir l'élément.", en: "The item could not be opened." },
  process_error: { fr: "Erreur du processus.", en: "Process error." },
  process_start_failed: { fr: "Impossible de démarrer le processus.", en: "The process could not be started." },
  process_timeout: { fr: "Le processus a dépassé le temps imparti.", en: "The process timed out." },
  quarantine_conflict: { fr: "Un fichier du même nom existe déjà à l'emplacement d'origine.", en: "A file with the same name already exists at the original location." },
  quarantine_invalid: { fr: "L'entrée de quarantaine est invalide.", en: "The quarantine entry is invalid." },
  quarantine_missing: { fr: "Le fichier en quarantaine est introuvable.", en: "The quarantined file was not found." },
  remote_base_invalid: { fr: "L'adresse de la configuration distante est invalide.", en: "The remote configuration address is invalid." },
  resolution_height_invalid: { fr: "La hauteur doit être comprise entre 360 et 4320 pixels.", en: "Height must be between 360 and 4320 pixels." },
  resolution_width_invalid: { fr: "La largeur doit être comprise entre 640 et 7680 pixels.", en: "Width must be between 640 and 7680 pixels." },
  response_too_large: { fr: "La réponse du serveur est trop volumineuse.", en: "The server response is too large." },
  runtime_config_invalid: { fr: "La configuration du lanceur est invalide.", en: "The launcher configuration is invalid." },
  server_offline: { fr: "Le serveur est hors ligne.", en: "The server is offline." },
  settings_window_unavailable: { fr: "La fenêtre des paramètres est indisponible.", en: "The settings window is unavailable." },
  theme_unsupported: { fr: "Ce thème n'est pas pris en charge.", en: "This theme is not supported." },
  unresolved_placeholder: { fr: "Un paramètre obligatoire du lanceur n'est pas défini.", en: "A required launcher value is not set." },
  unsafe_path: { fr: "Le chemin demandé n'est pas sûr.", en: "The requested path is not safe." },
  update_checksum_invalid: { fr: "L'empreinte de la mise à jour est invalide.", en: "The update checksum is invalid." },
  update_failed: { fr: "La mise à jour a échoué.", en: "The update failed." },
  update_helper_failed: { fr: "Impossible de lancer l'assistant de mise à jour.", en: "The update helper could not be started." },
  update_helper_missing: { fr: "L'assistant de mise à jour est introuvable.", en: "The update helper is missing." },
  update_manifest_invalid: { fr: "Le manifeste de mise à jour est invalide.", en: "The update manifest is invalid." },
  update_not_required: { fr: "Aucune mise à jour n'est nécessaire.", en: "No update is required." },
  update_schema_unsupported: { fr: "Ce manifeste de mise à jour n'est pas pris en charge.", en: "This update manifest is not supported." },
  update_signature_invalid: { fr: "La signature de la mise à jour est invalide.", en: "The update signature is invalid." },
  update_signature_missing: { fr: "La signature de la mise à jour est manquante.", en: "The update signature is missing." },
  update_unavailable: { fr: "Aucune mise à jour n'est disponible pour cette plateforme.", en: "No update is available for this platform." },
  username_invalid: { fr: "Le pseudo Minecraft est invalide (3 à 16 caractères, lettres, chiffres et _).", en: "The Minecraft username is invalid (3 to 16 characters: letters, digits and _)." },
  verification_failed: { fr: "La vérification du fichier a échoué.", en: "The file verification failed." },
  version_inheritance_cycle: { fr: "La génération de version Minecraft contient une boucle.", en: "The Minecraft version inheritance contains a cycle." },
  version_inheritance_too_deep: { fr: "La génération de version Minecraft est trop profonde.", en: "The Minecraft version inheritance is too deep." },
  version_json_invalid: { fr: "Le fichier de version Minecraft est invalide.", en: "The Minecraft version file is invalid." },
  version_not_found: { fr: "La version de Minecraft est introuvable.", en: "The Minecraft version was not found." },
  world_missing: { fr: "Le monde est introuvable.", en: "The world was not found." },
  archive_error: { fr: "L'archive est invalide ou endommagée.", en: "The archive is invalid or damaged." },
  file_already_exists: { fr: "Le fichier existe déjà.", en: "The file already exists." },
  file_truncated: { fr: "Le fichier est incomplet ou tronqué.", en: "The file is incomplete or truncated." },
  invalid_encoding: { fr: "L'encodage du texte est invalide.", en: "The text encoding is invalid." },
  invalid_json: { fr: "Le fichier JSON est invalide.", en: "The JSON file is invalid." },
  invalid_number: { fr: "Le nombre est invalide.", en: "The number is invalid." },
  invalid_signature: { fr: "La signature est invalide.", en: "The signature is invalid." },
  invalid_toml: { fr: "Le fichier TOML est invalide.", en: "The TOML file is invalid." },
  invalid_version: { fr: "Le numéro de version est invalide.", en: "The version number is invalid." },
  permission_denied: { fr: "Accès refusé.", en: "Permission denied." },
};

function buildStrings(base: Record<string, string>, lang: Lang): Record<string, string> {
  const out = { ...base };
  for (const [code, copy] of Object.entries(errors)) out[`error_${code}`] = copy[lang];
  return out;
}

export const strings: Record<Lang, Record<string, string>> = {
  fr: buildStrings(fr, "fr"),
  en: buildStrings(en, "en"),
};

/**
 * Resolves the UI language. An explicit "fr" or "en" setting wins; otherwise
 * the player's preferred system languages are scanned in order and the first
 * supported one is used. Unsupported systems fall back to English.
 */
export function resolveLanguage(
  setting: string | undefined | null,
  languages?: readonly string[],
): Lang {
  const chosen = (setting || "").trim().toLowerCase();
  if (chosen === "fr" || chosen.startsWith("fr-")) return "fr";
  if (chosen === "en" || chosen.startsWith("en-")) return "en";
  const preferred =
    languages && languages.length > 0
      ? languages
      : typeof navigator !== "undefined"
        ? navigator.languages && navigator.languages.length > 0
          ? navigator.languages
          : [navigator.language]
        : [];
  for (const value of preferred) {
    const tag = String(value || "").trim().toLowerCase();
    if (tag === "fr" || tag.startsWith("fr-")) return "fr";
    if (tag === "en" || tag.startsWith("en-")) return "en";
  }
  return "en";
}

export function pickText(value: Localized | undefined, lang: Lang): string {
  if (!value) return "";
  if (typeof value === "string") return value;
  return (lang === "fr" ? value.fr || value.en : value.en || value.fr) || "";
}

export function fillTemplate(template: string, params?: Record<string, string>): string {
  if (!params) return template;
  return template.replace(/\{(\w+)\}/g, (match, key: string) => params[key] ?? match);
}

export interface ErrorParts {
  code: string;
  detail?: string;
  params?: Record<string, string>;
}

export function errorParts(error: unknown): ErrorParts {
  if (typeof error === "string") return { code: error };
  if (error && typeof error === "object") {
    const value = error as { code?: unknown; detail?: unknown; params?: unknown };
    if (typeof value.code === "string") {
      return {
        code: value.code,
        detail: typeof value.detail === "string" ? value.detail : undefined,
        params:
          value.params && typeof value.params === "object"
            ? (value.params as Record<string, string>)
            : undefined,
      };
    }
  }
  return { code: "unknown_error" };
}

/** Translates a backend or frontend error code with the current language. */
export function errorText(
  t: (key: string) => string,
  code: string,
  params?: Record<string, string>,
  detail?: string,
): string {
  const key = `error_${code}`;
  const template = t(key);
  if (template !== key) return fillTemplate(template, params);
  return detail ? `${code} · ${detail}` : code;
}

/** Converts an unknown thrown value (usually a Tauri UserError) to UI text. */
export function errorMessage(t: (key: string) => string, error: unknown): string {
  if (typeof error === "string") return errorText(t, error);
  const parts = errorParts(error);
  return errorText(t, parts.code, parts.params, parts.detail);
}

export function bytes(value: number): string {
  if (value > 1024 * 1024 * 1024) return `${(value / 1024 / 1024 / 1024).toFixed(1)} GB`;
  if (value > 1024 * 1024) return `${(value / 1024 / 1024).toFixed(1)} MB`;
  if (value > 1024) return `${(value / 1024).toFixed(0)} KB`;
  return `${value} B`;
}
