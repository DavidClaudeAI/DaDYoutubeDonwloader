# YouTube Downloader (YTD)

Un petit logiciel Windows qui télécharge les vidéos YouTube de tes montages **par projet**, plusieurs à la suite, les
prépare pour DaVinci Resolve, les **range lui-même** dans le dossier du projet et tient la liste des sources (titre,
chaîne, adresse) prête à coller dans l'article. Une extension Brave sert seulement à dire « ajoute cette vidéo à mon
projet ».

> Référence complète (décisions, architecture, garanties, essais) : [`docs/CADRAGE-GESTIONNAIRE-FILE.md`](docs/CADRAGE-GESTIONNAIRE-FILE.md).
> Maquette : `design/maquette.pen` (Pencil).

## Ce qu'il fait

- **Projets** : un nom et un dossier (`<dossier des montages>\<nom>` proposé tout seul, ou n'importe quel dossier choisi). Projet actif en
  rouge, projets terminés rangés dans « TERMINÉS », rouvrables.
- **File globale** : 2 téléchargements à la fois (1 à 4), **une seule conversion** à la fois ; pause, reprise,
  annulation, « Réessayer », « Passer en premier », « Tout mettre en pause » (pendant un export Resolve).
- **Pour Resolve** : meilleure qualité jusqu'en 4K, SDR d'abord ; AV1 8 bits, H.264 et HEVC gardés tels quels ; VP9
  et AV1 10 bits convertis en HEVC par la carte graphique (NVENC) ; son en AAC. Le fichier final est **vérifié**
  (durée, son) avant d'être rangé.
- **Rangement** : `Titre de la vidéo.mp4` dans le dossier du projet, **jamais d'écrasement** (`(2)`, `(3)`…). Le
  logiciel **ne supprime jamais une vidéo rangée** ; « Retirer du projet » la sort seulement de la liste et des sources.
- **`sources.txt`** dans chaque projet, mis à jour à chaque vidéo rangée ; « Copier les sources » le met dans le
  presse-papiers.
- **Compte YouTube de secours** : si YouTube bloque (« Sign in to confirm you're not a bot »), le logiciel réessaie
  avec un compte Google de secours (jamais ton compte principal), gardé chiffré par Windows, 10 essais par heure au
  plus (au-delà, la vidéo attend le prochain essai libre et repart seule). Cookies expirés : une fenêtre de YTD
  propose de le reconnecter en un clic (Brave s'ouvre en privé sur Google, la fenêtre se ferme seule une fois
  connecté ; l'envoi automatique exige un code à usage unique tiré par YTD à chaque clic, valable 15 min) et les
  vidéos en attente repartent toutes seules.
- **Toujours là** : démarre avec Windows (icône près de l'horloge), la file survit à un redémarrage, un petit toast de
  YTD (cliquable, en bas à droite) signale les vidéos ajoutées, rangées ou en erreur.

## Installer

1. **ffmpeg** (avec `hevc_nvenc`) et **Node.js** doivent être installés (WinGet : `Gyan.FFmpeg`, `OpenJS.NodeJS`).
2. Lancer `YTD-installation-<version>.exe` (sans droits d'administrateur). Il installe le logiciel dans
   `%LOCALAPPDATA%\Programs\YTD`, yt-dlp dans `%LOCALAPPDATA%\YTD\outils` (mis à jour tout seul chaque jour), le
   déclare à Brave et au démarrage de Windows.
3. **L'extension** : `brave://extensions` → « Mode développeur » → « Charger l'extension non empaquetée » → le dossier
   `ytd/extension`. Son identifiant doit être `padgpenildahhcohgoicobmgcmgniocp`. Puis « Détails » → **« Autoriser en
   navigation privée »** (nécessaire pour connecter le compte de secours).
4. Dans le logiciel : **Réglages → Dossier des montages**.
5. Compte de secours (facultatif) : sur une page YouTube, popup de l'extension → Réglages → « Connecter », se connecter
   dans la fenêtre privée avec l'adresse de secours, puis « J'ai fini ».
   Toutes les autres fenêtres privées doivent être fermées (elles partagent les mêmes cookies). Ensuite, quand les
   cookies expirent, YTD propose lui-même « Reconnecter le compte de secours ».

## Utiliser

- Sur une vidéo YouTube : le bouton **« ＋ Ajouter »** de la page (projet actif), ou le popup (choix du projet,
  nouveau projet). On peut fermer le popup et Brave : le logiciel continue.
- **Un passage seulement** : à côté de « ＋ Ajouter », les boutons **« ⇤ Début »** et **« Fin ⇥ »** retiennent la
  position de lecture ; « Ajouter » ne télécharge et ne convertit alors que ce morceau (début seul : jusqu'à la fin ;
  fin seule : depuis le début ; « × » efface). Fichier rangé avec le passage dans son nom (`Titre [12m34-12m39].mp4`).
  Indisponible pendant une pub, un direct, une première et sur les Shorts.
- Dans les résultats d'une recherche YouTube : un bouton **« ＋ Ajouter »** sur chaque vidéo (projet actif), qui
  devient « ✓ Ajoutée » ; rien sur les Shorts, chaînes, playlists et publicités.
- La fenêtre (icône près de l'horloge, ou menu Démarrer) montre la file du projet : onglets Tout / En cours / Rangés /
  Erreurs, actions sur chaque vidéo, « Copier les sources », « Ouvrir le dossier ».

## Où sont les choses

| Quoi | Où |
|---|---|
| Logiciel | `%LOCALAPPDATA%\Programs\YTD\ytd.exe` |
| Mémoire (projets, file) | `%LOCALAPPDATA%\YTD\etat.json` (+ `.bak`) |
| Journal (14 jours, sans contenu ni cookie) | `%LOCALAPPDATA%\YTD\journal\` |
| Compte de secours (chiffré DPAPI) | `%LOCALAPPDATA%\YTD\secours.bin` |
| Fichiers en cours | `<dossier du projet>\.ytd-en-cours\` (caché) |
| yt-dlp (mis à jour chaque jour) | `%LOCALAPPDATA%\YTD\outils\` |
| Vignettes | `%LOCALAPPDATA%\YTD\vignettes\` |
| Copie d'essai des cookies (effacée après chaque essai, au démarrage, à « Quitter ») | `%LOCALAPPDATA%\YTD\cookies-essai\` |

## Développement

Rust (espace de travail `ytd/` : `coeur` = la logique sans fenêtre, `app` = l'exécutable Windows), Slint pour les
fenêtres, extension Manifest V3 dans `ytd/extension/`.

```sh
cd ytd
cargo test                       # cœur, liaison de bout en bout, moteur avec de faux outils (sans réseau)
cargo clippy --all-targets       # zéro avertissement
cargo test -p ytd --test moteur_reel -- --ignored --nocapture   # une vraie vidéo (réseau, compte de secours)
cargo run -p ytd --example apercu -- apercu.ppm [nouveau|sources|reglages]   # fenêtres rendues en mémoire
cargo build --release -p ytd
"C:\Program Files (x86)\Inno Setup 6\ISCC.exe" installeur\ytd.iss   # prend %LOCALAPPDATA%\YTD\outils\yt-dlp.exe ; /DYtDlp=<chemin> pour un autre
```

Une mise à jour ou une désinstallation arrête les `ytd.exe` en cours (y compris les relais de Brave, qui se relancent
seuls) ; le logiciel lui-même demande à être fermé.

`YTD_ESSAI=<nom>` isole une instance d'essai (autre dossier, autre liaison, autre verrou). Le crochet de commit
`.githooks/pre-commit` (à copier dans `.git/hooks/`) refuse tout fichier qui ressemble à des cookies ou à une clé :
**le dépôt est public**.

## L'ancien outil

L'ancienne extension (`Extension Chrome/`) et son serveur Node (`backend/`, port 3010) ont été retirés le 28/12/2026,
après la validation de YTD sur le PC (bascule acceptée par David). Ils restent dans l'historique Git si besoin.

## Avertissement légal

Le téléchargement de vidéos YouTube peut violer les conditions d'utilisation de YouTube. Outil personnel : respecte
les droits d'auteur, les conditions d'utilisation de YouTube et la loi.
