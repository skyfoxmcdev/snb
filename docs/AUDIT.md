# Audit du launcher — 18 décembre 2026

## 1. Ce que fait le launcher

Sky & Beyond Launcher est une application de bureau **Tauri 2** :

- **Interface** : React 19, TypeScript et Vite (`src/`), en français et en anglais,
  avec deux fenêtres (`main` et `settings`). Le titre est personnalisé sous
  Windows et Linux ; macOS utilise la barre de titre native superposée.
- **Backend** : commandes Tauri dans `src-tauri/src/main.rs` (état, fenêtres,
  processus de jeu, mises à jour, appels au moteur).
- **Moteur** : `crates/snb-core` (sans dépendance Tauri) gère la configuration
  distante, les téléchargements vérifiés, Java 21 (Adoptium), Minecraft 1.21.1,
  NeoForge 21.1.248, AutoModpack, Modrinth, le Shield, les sauvegardes, les
  diagnostics et le manifeste de mise à jour.
- **Assistant de mise à jour** : `crates/snb-updater`, livré comme sidecar
  `snb-updater`. Il sauvegarde l'installation, installe la nouvelle version,
  attend le marqueur de santé écrit par l'interface (`update-health.json`) et
  restaure l'ancienne version en cas d'échec.

Flux de mise à jour : au démarrage, le launcher lit
`https://skyfoxmcdev.github.io/snb/launcher/update-manifest.json`, choisit
l'entrée de sa plateforme (`windows-x86_64`, `macos-aarch64`, `macos-x86_64` ou
maintenant `linux-x86_64`), télécharge le paquet, vérifie taille, SHA-256 et
signature Ed25519 éventuelle, puis lance le helper.

## 2. Constats de l'audit

1. **Linux n'était pas livrable** : aucune cible Tauri Linux, aucun workflow de
   build, aucune entrée de manifeste. Le code du helper prévoyait un
   `installer --silent` invalide pour un paquet `.deb` et copiait le répertoire
   de l'application monté en lecture seule.
2. **Publication partielle possible** : les workflows Windows et macOS séparés
   attachaient leurs fichiers au même GitHub Release. Le tag `v0.3.1` n'avait
   que l'installateur Windows alors que le code macOS existait déjà. Un échec
   macOS laissait la release Windows en ligne.
3. **Pas de build complet à chaque changement** : la CI ne compilait que le
   frontend et le workspace, sans paquet Windows ni paquet Linux.
4. **Version non contrôlée partout** : la cohérence des versions n'était
   vérifiée que dans le workflow macOS.
5. **Secrets Apple non transmis** : le workflow macOS documentait les secrets
   de signature, mais ne les exportait pas dans l'environnement de `tauri build`.
6. **Manifeste incomplet** : seule l'entrée Windows existait. Le script
   `prepare-release.mjs` ne connaissait que trois clés et se contentait d'un
   avertissement pour les plateformes manquantes.

## 3. Corrections apportées

- **Linux AppImage** : `src-tauri/tauri.linux.conf.json` cible `appimage`.
  `snb-updater` remplace atomiquement le fichier `.AppImage` (copie temporaire,
  renommage, sauvegarde, rollback, nettoyage des restes) et relance l'ancien
  fichier si la nouvelle version ne répond pas au contrôle de santé.
- **Extension autorisée** : côté Linux, seuls les paquets `.AppImage` sont
  acceptés. Un `.deb` est refusé car il demanderait des droits administrateur.
- **Build systématique** : `.github/workflows/release.yml` construit Windows,
  macOS et Linux à chaque push sur `main`, à chaque pull request, sur tag `v*`
  et sur lancement manuel. Les anciens workflows séparés sont supprimés.
- **Publication atomique** : le job `publish` attend les trois builds, vérifie
  la présence des trois fichiers, puis crée ou met à jour une seule release.
- **Contrôle des versions** : un job `version` compare `package.json`,
  `src-tauri/tauri.conf.json`, `Cargo.toml` et, sur un tag, `v<version>`.
- **Signature macOS** : les secrets Apple présents sont exportés vers
  l'environnement du build ; aucun secret ne bloque un build non signé.
- **Manifeste** : `prepare-release.mjs` attend désormais aussi
  `linux-x86_64`.
- **Validation Linux** : le workflow extrait l'AppImage, vérifie l'exécutable,
  le sidecar `snb-updater` et le fichier `.desktop`, puis démarre réellement
  l'application sous Xvfb jusqu'au marqueur de santé.

## 4. Limites et points restants

- La release Linux est une **AppImage x86_64**. Pas de `.deb`, `.rpm` ni ARM64.
- Les builds macOS et Windows sont produits par GitHub Actions ; le poste de
  travail d'audit est Linux et ne peut pas les exécuter localement.
- La signature Authenticode Windows et la signature/notarisation macOS restent
  optionnelles tant que les certificats et secrets ne sont pas configurés.
- La mise à jour du manifeste Pages reste une étape après publication de la
  release : le workflow ne commite pas `repository/` à la place du mainteneur.
- Le téléchargement/installation réels de Minecraft et une partie en ligne
  n'ont pas été testés ici.
