# Cadrage — le gestionnaire de file « YouTube Downloader » (YTD)

> Branche `chantier/gestionnaire-file` · cadrage du 28/12/2026 · **v2, après la relecture Fable** (45 constats, tous
> traités ci-dessous ou renvoyés à une décision de David, §12) · **aucun code avant la validation de David**.
> Maquette : `design/maquette.pen` (à ouvrir dans Pencil).

## 1. En une phrase, et pour quelqu'un qui ne code pas

Aujourd'hui, tout se passe **dans le popup du navigateur** : une seule vidéo à la fois, et si le popup se ferme, le
fichier final n'est jamais récupéré. Demain, le navigateur ne sert plus qu'à **dire « ajoute cette vidéo à mon projet
Vidéo 18 »**. Un petit logiciel Windows, lancé tout seul au démarrage, s'occupe du reste : il télécharge plusieurs
vidéos à la suite, les prépare pour DaVinci Resolve, les **range lui-même** dans le dossier du projet, et tient la
**liste des sources** (titre, chaîne, adresse) prête à coller dans l'article.

Analogie : aujourd'hui tu attends au guichet que ta commande soit prête. Demain tu déposes tes commandes dans une boîte
aux lettres, et le facteur les livre directement dans le bon dossier.

## 2. Ce qui est décidé (mots de David, 28/12)

| Sujet | Décision |
|---|---|
| Nom | **YouTube Downloader**, **YTD** en court. |
| Plateforme | **PC Windows seulement.** Une version Mac pourra venir plus tard (Rust le permet) : on n'écrit rien qui l'empêche. |
| Langage | **Rust**, comme Kéo Ordinateur (léger, rapide, stable). |
| Organisation | Par **projet** : un nom (« Vidéo 18 ») et un dossier de rangement. Le logiciel garde la liste de tout ce qui a été téléchargé pour ce projet. |
| Interface | Une vraie fenêtre « façon eMule » : tableau des vidéos rangées, en cours, en attente, en erreur. |
| Créer un projet | **Depuis le logiciel ET depuis l'extension.** |
| Sources | Un **fichier texte** par projet : nom de la vidéo, nom de la chaîne, URL — à copier-coller dans l'article. |
| Raccourci `.url` | **Supprimé** : la liste des sources le remplace. |
| Fichiers rangés | **Le logiciel ne supprime jamais une vidéo rangée** : ce sont des fichiers du projet de montage. Nettoyer la liste ne touche pas au disque. |
| Bouton dans la page YouTube | **« Ajouter »** : ajoute directement au projet actif, avec un petit message sur la page. |
| Projets terminés | Rubrique « TERMINÉS » repliée en bas de la colonne, qu'on déplie ; on peut rouvrir un projet. |
| Cookies YouTube | **Compte de secours** (adresse Gmail de spam), connecté une fois depuis une fenêtre privée, utilisé en arrière-plan seulement si YouTube bloque ; le compte principal n'est jamais lu (D1, §12). |
| Démarrage | **Automatique** avec Windows ; plus de terminal ni de `npm start`. |
| Dépôt | **Le même** (`DaDYoutubeDonwloader`, **public**), branche dédiée ; le guide (README) est réécrit. |
| Ce qu'on garde | Le choix de qualité (meilleure ≤ 4K, SDR d'abord, AV1 préféré) et la conversion pour Resolve. |
| Ajouts acceptés | 2 téléchargements en parallèle mais **1 seule préparation** à la fois ; file qui survit à un redémarrage ; « Réessayer » ; alerte « déjà dans le projet » ; plus tard, comparer avec la timeline Resolve. |
| Relecture | Cadrage relu par **Fable** (fait, v1 → v2). |

## 3. Le parcours, vu par David

1. **Début d'un montage** — « Nouveau projet » : le petit **+** à droite de « PROJETS » dans le logiciel, ou
   « Nouveau projet… » en bas de la liste des projets du popup. Nom `Vidéo 19` ; dossier proposé tout seul
   (`<dossier des montages>\Vidéo 19`, sans sous-dossier « Sources » imposé depuis le banc du 28/12). Depuis le popup, la vidéo ouverte est ajoutée dans le même geste.
   Pour un autre dossier, « Choisir un autre dossier… » ouvre **seulement** la fenêtre Windows de choix de dossier
   (le popup se ferme) ; le logiciel crée le projet avec le nom tapé, le rend actif, y ajoute la vidéo et le confirme
   par un toast (banc du 28/12, §6.2).
2. **Pendant 3 à 5 jours** — sur une vidéo YouTube : le bouton **« Ajouter »** de la page (projet actif), ou le popup
   (choix du projet). Confirmation « 4ᵉ dans la file » ; on passe tout de suite à la vidéo suivante.
3. **En arrière-plan** — le logiciel télécharge (2 à la fois), prépare pour Resolve (1 à la fois), vérifie le fichier,
   puis range `Titre de la vidéo.mp4` dans le dossier du projet. Un **toast de YTD** le signale (regroupés si
   plusieurs vidéos finissent ensemble ; voir « Toasts » plus bas).
4. **Si YouTube bloque** — message en clair et « Réessayer » ; le logiciel réessaie avec le compte de secours ; si ses cookies ont expiré, il demande de le reconnecter (une
   minute).
5. **Pendant un export Resolve** — « Tout mettre en pause » (menu de l'icône) libère le réseau et la carte graphique.
6. **Fin du montage** — « Copier les sources » : la liste va dans le presse-papiers ; elle est aussi dans
   `sources.txt`, dans le dossier du projet. Le projet passe dans « TERMINÉS ».

## 4. Visuel — la maquette

Trois planches dans `design/maquette.pen` :

1. **Fenêtre principale** — colonne de gauche : « PROJETS » avec le **+** à droite, la liste (actif en rouge), la
   rubrique repliable « TERMINÉS (6) », « Réglages ». À droite : nom du projet, dossier, compteurs, « Copier les
   sources », « Ouvrir le dossier », onglets Tout / En cours / Rangés / Erreurs, puis le tableau : vignette, titre +
   chaîne, durée, taille, état (barre rouge = téléchargement, barre bleu-vert = préparation, pastilles), actions. En
   bas, la barre d'état : ce qui tourne, cookies, version de yt-dlp.
2. **Popup de l'extension, 5 situations** — A : ajouter au projet choisi ; B : confirmation ; C : déjà dans le projet ;
   D : logiciel fermé ; E : nouveau projet depuis le popup. **À ajouter après validation** (constat 19) : F « logiciel
   non installé ou liaison cassée ».
3. **Fenêtres secondaires** — Nouveau projet ; aperçu des sources ; Réglages (démarrage avec Windows, notifications,
   téléchargements simultanés, yt-dlp, cookies, dossier des montages) ; menu de l'icône ; notification.

## 5. Ce qui change dans le dépôt

| Élément | Sort |
|---|---|
| `Extension Chrome/content.js` | **Gardé**, adapté : le bouton de la page devient « Ajouter » et passe par le service worker (un script de page ne peut pas parler au logiciel). |
| `Extension Chrome/popup.*` | **Réécrit** (situations A à F). Le popup ne parle **qu'au service worker**, jamais directement au logiciel. |
| `Extension Chrome/background.js` | **Réécrit** : son code actuel est mort. Il devient **le seul point de liaison** avec le logiciel (§6.1). |
| `Extension Chrome/manifest.json` | Clé publique `key` (identifiant fixe), permissions `nativeMessaging`, `cookies` (compte de secours, D1), autorisation en navigation privée, accès `youtube.com` seul ; `downloads` retirée. |
| `Extension Chrome/filename.js` + test | **Retirés** à la bascule ; leurs règles (dont le repli `youtube_<id>`) passent côté Rust, avec leurs tests. |
| `backend/` (Node) | **N'est plus lancé dès que la liaison (lot 2) fonctionne** (il répond à toutes les origines). Retiré au lot 6 **avec l'accord de David**, ainsi que `backend/cookies.txt` (vrais cookies, à côté d'un dépôt public : suppression soumise à son accord). |
| Nouveau `ytd/` | Le logiciel Rust (espace de travail `coeur` + `app`, comme Kéo Ordinateur). |
| Nouveau `installeur/` | Inno Setup, comme Kéo. |
| `README.md` | Réécrit. |
| `.gitignore` + contrôle avant commit | **Écrits avant le lot 0** : cookies, `.pem`, journaux, exports d'essai, binaires, `.ytd-en-cours/`. Un crochet de commit refuse ces motifs (plutôt qu'un `git status` regardé à la main). |

## 6. Architecture technique

### 6.1 Les pièces et la liaison

```
 page YouTube ─┐                                     Brave lance le relais (native messaging)
 popup ────────┴─► service worker de l'extension ═══► relais (ytd.exe --relais) ──tube nommé──► YTD (fenêtre + file)
                   (seul à tenir la connexion)                                                 ├─ yt-dlp.exe
                                                                                               ├─ ffprobe / ffmpeg
                                                                                               └─ dossiers des projets
```

- **Le service worker est le seul point de liaison.** Il ouvre `runtime.connectNative` au démarrage de Brave et le
  garde : la connexion maintient le service worker en vie (Chrome ≥ 105, documenté). Le popup et la page lui parlent
  par messages internes. **Pourquoi** : le popup se ferme dès qu'il perd le focus — par exemple quand une fenêtre
  s'ouvre — et une réponse adressée au popup n'aurait plus de destinataire (constat 15).
  - Port coupé (logiciel quitté, relais mort) → nouvelle tentative avec attente croissante (1 s, 2 s, 5 s, puis 30 s).
- **Native messaging plutôt qu'un port local** : une page web ne peut pas joindre le relais, seule l'extension dont
  l'identifiant figure dans `allowed_origins` le peut. L'identifiant est fixé par la clé publique `key` du manifeste.
  La clé privée `.pem` n'est **jamais** versionnée.
  - Déclaration dans les deux clés `HKCU\Software\Google\Chrome\NativeMessagingHosts\<nom>` et
    `HKCU\Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\<nom>`. Les deux existent sur le PC, remplies
    par un autre logiciel. **Laquelle Brave lit-il ? Non documenté : essai L0-①.**
- **Le relais** (même `.exe`, mode `--relais`) :
  - vérifie que son premier argument est l'origine attendue, sinon il s'arrête ;
  - **ne prend pas** le verrou d'instance et ne réveille jamais la fenêtre ;
  - n'écrit **rien d'autre que le protocole** sur sa sortie standard (paniques et traces → journal) ;
  - transmet chaque message reçu **en entier** avant de sortir ; un message tronqué est jeté ;
  - lance le logiciel principal **seulement sur demande explicite** (§6.2), **détaché** (sans hériter de ses
    entrées-sorties ni de sa durée de vie), et attend au plus 10 s qu'il réponde ;
  - **vérifie que le serveur du tube est bien l'exécutable YTD** (chemin du processus serveur) avant de lui
    transmettre quoi que ce soit.
- **Le tube nommé** : nom contenant le SID de l'utilisateur ; descripteur de sécurité **explicite** limité à ce SID
  (par défaut Windows accorde la lecture à Everyone et au compte anonyme — documenté par Microsoft) ; clients distants
  refusés ; `FILE_FLAG_FIRST_PIPE_INSTANCE` (un autre programme ne peut pas créer le tube avant nous).
  - **Limite assumée** : un programme qui tourne déjà sous le compte de David peut ouvrir le tube ou lancer l'exécutable
    en mode relais. Ce chantier protège contre les pages web et les autres comptes, pas contre un programme déjà
    installé sur la session.
- **Le logiciel principal** : instance unique (verrou nommé) ; un second lancement réveille la fenêtre existante ; le
  lancement avec Windows **n'ouvre pas** la fenêtre (icône seulement). Fenêtre Slint + icône près de l'horloge
  (`tray-icon`). Fermer la fenêtre ne coupe pas la file ; « Quitter » est dans le menu de l'icône (§6.3, arrêt).
- **Ce qui vient de Kéo et ce qui est neuf** : repris — icône, instance unique, démarrage avec Windows, presse-papiers,
  installeur. Neufs, à compter dans l'estimation et dont les licences sont à consigner — notifications Windows,
  fenêtre de choix de dossier, tube nommé, Job Objects, tableau à lignes sur mesure avec vignettes (capacités de Slint
  à vérifier au lot 0).

### 6.2 Le contrat entre l'extension et le logiciel

Messages JSON. Chaque message porte **`v`** (version du protocole, 1 au départ) et **`id`** (identifiant de demande,
unique, choisi par l'extension). Chaque réponse reprend l'`id`. Les erreurs ont un **code** et un message.
Limites du native messaging : 1 Mo du logiciel vers le navigateur, 64 Mio dans l'autre sens.

| Demande (service worker → logiciel) | Réponses possibles |
|---|---|
| `etat {videoId?}` | `etat {protocole, projets[{id, nom, termine, en_cours, erreurs}], actif, cookies_recus_a?, video?: {projetId, etat, date}}` — `etat` **ne lance jamais** le logiciel |
| `ajouter {videoId, projetId, forcer?}` | `ajoutee {position}` · `deja_presente {etat, date}` · `erreur {code}` |
| `creer_projet {nom, videoId?}` | `projet_cree {projetId, dossier, video_ajoutee?}` · `erreur {code: nom_vide \| nom_pris \| dossier_impossible}` |
| `creer_projet_autre_dossier {nom, videoId?}` | `ok` (nom vérifié tout de suite, sinon erreur `nom_vide` / `nom_pris`) — le logiciel ouvre seulement la fenêtre Windows de choix de dossier, puis crée le projet, le rend actif, ajoute la vidéo et le confirme par un toast (banc du 28/12) |
| `choisir_actif {projetId}` | `ok` — **le projet actif est global** (le même partout) ; choisir un projet dans le popup le rend actif |
| `ouvrir` | `ok` |
| `lancer` | (traité par le relais) `demarrage_en_cours` puis la réponse de `etat`, ou `logiciel_injoignable` après 10 s |
| `cookies_secours {liste}` (envoyé après la connexion en fenêtre privée) | `ok {recus_a}` · `erreur {code: domaine_refuse \| cookies_invalides}` |

Réponses **fabriquées par le relais** : `logiciel_ferme` (rien n'écoute sur le tube), `demarrage_en_cours`,
`logiciel_injoignable`. Erreurs communes : `type_inconnu`, `version`, `message_invalide`, `projet_inconnu`,
`projet_termine`, `video_invalide`.

**Mise à jour après la réalisation (28/12, passe finale)** — le contrat réellement implémenté :
- `etat` rend aussi `montages` (dossier des montages), `secours_connecte_le` (au lieu de `cookies_recus_a`) et le
  `dossier` de chaque projet (du logiciel vers l'extension seulement ; la page YouTube reçoit un état réduit, sans
  dossiers). `ajoutee` et `deja_presente` portent `projetId`.
- Codes d'erreur ajoutés : `memoire_non_ecrite` (rien n'est annoncé tant que la mémoire n'est pas écrite) et
  `cookies_non_gardes`. Le relais refuse lui-même un message invalide (sans rien lancer).
- Idempotence par **type + `id`** ; `ouvrir` et `creer_projet_autre_dossier` ne sont jamais gardés. Pour ces deux demandes, le relais (lancé par Brave,
  au premier plan) cède au logiciel le droit de passer devant (`AllowSetForegroundWindow`) ; « Ouvrir » ramène la
  fenêtre devant même si elle était déjà ouverte derrière Brave ou réduite (banc du 28/12).
- Chaque vidéo ajoutée depuis l'extension donne un toast « ＋ Ajoutée à <projet> · 2ᵉ dans la file » ; la page YouTube
  n'affiche plus de confirmation (seulement « déjà dans le projet » et les erreurs où YTD ne peut rien montrer).
- **Toasts (banc du 28/12, maquette planche 4)** : toutes les notifications sont de petites fenêtres de YTD, en bas à
  droite de l'écran principal au-dessus de l'horloge, le plus récent en bas, 3 au plus. Ajoutée, rangée, erreur, projet
  créé ou non créé. 6 s (erreur : 10 s), arrêtées sous la souris, fine barre du temps restant. **Un clic ouvre YTD
  devant Brave sur le projet** (onglet « Rangés » pour une vidéo rangée, « Erreurs » pour une erreur) ; × ferme sans
  rien ouvrir. Un toast du même genre encore affiché est complété (« 3 vidéos rangées ») et repart pour sa durée. Ils
  ne prennent jamais la main, même par-dessus une application en plein écran (fenêtre créée sans activation,
  `WS_EX_NOACTIVATE`, hors barre des tâches et Alt+Tab, coins arrondis de Windows 11). Case « Notifications » des
  réglages : les coupe, sauf les réponses à un geste (projet créé ou non depuis le popup) ; coupées, la page YouTube
  garde sa confirmation « Ajoutée » (réponse `ajoutee` avec `toast: false`). Les erreurs se regroupent aussi
  (« 4 vidéos en erreur »). Les fenêtres secondaires (question, nouveau projet, sources, réglages) s'ouvrent au centre
  de la fenêtre principale, ou de l'écran si elle est fermée. La racine d'un disque (`E:\`) est refusée comme dossier
  de projet. Un `sources.txt` déjà présent que YTD n'a pas écrit tel quel est gardé sous `sources (ancien).txt`, jamais
  écrasé (relecture de la PR). Les notifications Windows ne sont plus utilisées (l'installeur efface l'identité
  `AppUserModelId` déclarée avant).
- Dans la fenêtre, **regarder un projet ne le rend pas actif** (bouton « Rendre actif ») ; dans le popup, choisir un
  projet le rend actif — **confirmé par David le 28/12**. « Annuler » n'est plus proposé dans la fenêtre (**confirmé le 28/12**) : « Retirer du
  projet » (avec confirmation) arrête et efface le travail en cours, ou sort une vidéo rangée de la liste sans toucher
  au fichier.

**Règles du contrat**
- **Idempotence** : une demande déjà traitée (même `id`) renvoie la même réponse, sans refaire l'action. Si le port
  tombe pendant un `ajouter`, l'extension rejoue la demande après reconnexion avec le même `id`.
- **Rien ne dépend du popup** : la création avec choix de dossier se fait dans le logiciel, pas dans le popup (la
  fenêtre de choix passerait derrière Brave et fermerait le popup — constat 34).
- **Le logiciel valide tout** : `videoId` = exactement 11 caractères `A-Z a-z 0-9 _ -` (un identifiant valide qui
  commence par `-` est accepté et **toujours** passé à yt-dlp dans une URL complète, jamais seul en argument) ; un
  projet inconnu ou terminé est refusé ; un nom de projet est nettoyé comme un nom de fichier. **Aucun chemin ne vient
  jamais de l'extension.**
- **Ce qui est journalisé** d'un message : son type et son `id`, **jamais son contenu**.
- Le popup et la page gèrent explicitement : doublon, logiciel fermé (D), aucun projet actif (proposer d'en créer
  un), liaison cassée (F : « hôte introuvable » ou « accès interdit », avec la marche à suivre).

### 6.3 La file : états, actions, arrêts

**La file est globale** (tous projets confondus) : la position (« 4ᵉ ») et « remonter » s'y rapportent, et les limites
de simultanéité aussi. Chaque vidéo garde l'identifiant de son projet.

| État | Occupe | Pause | Annuler | Réessayer | Retirer du projet | Au redémarrage | Fichiers |
|---|---|---|---|---|---|---|---|
| `en_attente` | — | → `en_pause` | → `annulee` | — | oui | reste | aucun |
| `informations` | 1 place de téléchargement | → `en_pause` | → `annulee` | — | oui | → `en_attente` | aucun |
| `telechargement` | 1 place de téléchargement | → `en_pause` (garde les `.part`) | → `annulee` (efface) | — | oui (efface) | reprend (`.part`) | `.part` de travail |
| `telechargee` (attend la préparation) | **rien** (libère sa place) | → `en_pause` | → `annulee` | — | oui (efface) | reste | source complète |
| `preparation` | la place de préparation | non (s'annule) | → `annulee` | — | oui (efface) | → `telechargee` | source + sortie partielle (effacée) |
| `verification` | la place de préparation | non | → `annulee` | — | oui | → `telechargee` | sortie complète |
| `rangee` | — | — | — | — | oui : sort de la liste, **fichier gardé** (et sort de `sources.txt`, D2) | reste | le `.mp4` rangé |
| `en_pause` | — | reprendre → l'état d'avant | → `annulee` | — | oui | reste | gardés |
| `erreur` | — | — | → `annulee` | → reprend à l'étape qui a échoué | oui | reste | gardés jusqu'à annuler / réessayer |
| `annulee` | — | — | — | → `en_attente` | (retirée tout de suite de l'affichage) | — | effacés |
| `projet_injoignable` (disque absent ou plein) | — | → `en_pause` | → `annulee` | reprend **seul** au retour du disque | oui | reste | gardés |

- **Étapes** : informations (`yt-dlp --print` : titre, **chaîne**, durée, vignette, **`live_status`**, disponibilité) →
  téléchargement → préparation → **vérification** (ffprobe relit le `.mp4` final ; la durée doit correspondre à celle
  attendue, à 2 s près ; un code de sortie 0 ne suffit pas — constat 39) → rangement.
- **Refus clairs à l'étape informations** : direct en cours, première à venir, vidéo privée, supprimée, réservée aux
  membres, limitée par l'âge (sauf avec le compte de secours).
- **Ordre des essais, écrit une fois pour toutes** (au plus 3, l'essai en cours est mémorisé dans l'état pour qu'une
  pause ne reparte pas du mauvais) :
  1. format préféré (meilleure ≤ 2160p, SDR d'abord), sans cookies ;
  2. sur `nsig extraction failed`, SABR ou 403 → format de repli (fichier unique ≤ 2160p), sans cookies, après
     effacement des `.part` du premier essai (ils ne correspondent plus) ;
  3. sur « Sign in to confirm » ou robot → essai avec cookies, **avec le compte de secours, s'il est connecté**.
- **Pause / reprise** : l'arrêt forcé garde les `.part` ; `--continue` est le comportement par défaut de yt-dlp. La
  reprise réelle d'une 4K (deux `.part`, image et son) est **mesurée au lot 0** (L0-⑦) ; à défaut, la reprise repart
  de zéro, sans casser.
- **Simultanéité** : 2 téléchargements par défaut (1 à 4) et **1 seule préparation**. Une vidéo `telechargee` libère sa
  place de téléchargement. La préparation **décode sur le processeur et encode sur la carte** (NVENC) ; si NVENC
  échoue (pilote, sessions occupées par un export Resolve) → décision D3.
- **Tout mettre en pause** (menu de l'icône et fenêtre) : suspend téléchargements et préparation. Utile pendant un
  export Resolve.
- **Dossier de travail** : `<dossier du projet>\.ytd-en-cours\`, même disque que le rangement. Les fichiers de travail
  portent un nom fondé sur **l'identifiant de la vidéo** (comme `server.js`), jamais sur le titre. **Au démarrage,
  après avoir obtenu le verrou d'instance**, ne sont effacés que les fichiers qu'aucune ligne de `etat.json` ne
  référence (constat 1). Le logiciel n'efface **jamais rien hors de `.ytd-en-cours`**, et ne suit aucun lien.
- **Espace disque** : contrôlé avant le téléchargement (taille annoncée × 1,2) et avant la préparation (taille de la
  source). Manque de place → `projet_injoignable` avec le message « disque plein ».
- **Rangement sans écrasement** : le nom final prévu est **écrit dans l'état avant** le renommage ; renommage par
  `MoveFileExW` **sans** `MOVEFILE_REPLACE_EXISTING` ; s'il échoue parce que le nom existe → `(2)`, `(3)`… Au
  redémarrage, « nom final présent et fichier de travail absent » vaut `rangee` (pas de doublon `(2)` après une
  coupure — constat 3).
- **Noms de fichiers** : règles Windows (caractères interdits, `CON`, `NUL`, `COM1`…, points et espaces finaux), coupe
  par caractère entier (emoji), longueur contrôlée sur le **chemin complet** (`LongPathsEnabled` vaut 1 sur le PC,
  mais Resolve et l'Explorateur n'aiment pas les chemins très longs : 200 caractères de chemin au plus), repli
  `youtube_<id>` si le titre ne laisse rien. **Les espaces sont gardés** (`Titre de la vidéo.mp4`), comme le nom
  affiché.
- **Arrêt des programmes** : chaque yt-dlp, ffprobe et ffmpeg est lancé dans un **Job Object Windows** avec
  `KILL_ON_JOB_CLOSE`. Ainsi aucun programme ne survit au logiciel, même en cas de plantage ou de fermeture de session,
  et le ffmpeg que yt-dlp lance après coup est pris aussi (la course de `taskkill /T` est fermée). Les suppressions
  réessaient tant que Windows verrouille le fichier (10 × 200 ms, comme `server.js`).
- **« Quitter » pendant que la file tourne** : demande « 2 vidéos en cours — elles reprendront au prochain lancement »,
  puis arrêt propre (les `.part` sont gardés).
- **Projets** :
  - l'identifiant est stable et indépendant du nom ; renommer ne change que l'affichage ;
  - deux projets ne peuvent pas avoir le même dossier, ni un dossier inclus dans celui d'un autre (chemins comparés
    normalisés, sans tenir compte de la casse) ;
  - « Relocaliser le dossier » quand il a été déplacé ;
  - marquer un projet terminé est refusé tant qu'il a des vidéos actives ; on ne peut pas ajouter à un projet terminé
    (le rouvrir d'abord) ;
  - « supprimer un projet » le retire du logiciel seulement : ni le dossier ni les vidéos ne sont touchés.
- **Erreurs** : message en clair, détail dans le journal, « Réessayer ». Un disque débranché met le **projet** en
  `projet_injoignable` sans consommer d'essai ; la reprise est automatique au retour du disque.

### 6.4 La mémoire du logiciel

- `%LOCALAPPDATA%\YTD\etat.json` : projets, vidéos, états, essai en cours, dates ; **numéro de version du format**.
  Écriture : fichier temporaire, **vidage sur disque**, renommage ; la version précédente est gardée en `.bak`. Un
  `etat.json` illisible → lecture du `.bak` ; s'il est illisible aussi, le logiciel **refuse de démarrer à vide** et
  le dit, sans rien écraser.
- `sources.txt` dans le dossier de chaque projet : **régénéré** depuis la liste à chaque changement, écrit de façon
  atomique. Un échec d'écriture ne fait jamais échouer la vidéo. En tête, la ligne « Fichier tenu par YouTube
  Downloader — modifié à chaque vidéo rangée ». Une source par bloc, **dédoublonnée par identifiant de vidéo** (une
  vidéo ajoutée deux fois apparaît une fois) :

  ```
  Titre de la vidéo
  Nom de la chaîne
  https://www.youtube.com/watch?v=XXXXXXXXXXX
  ```
- **Journal** : `%LOCALAPPDATA%\YTD\journal\`, conservé 14 jours. Règles : jamais le contenu d'un message de
  l'extension ; yt-dlp jamais en mode verbeux ; masquage par **valeur connue** des cookies reçus (pas par motif).

### 6.5 Les cookies — compte de secours (D1 décidé : le détail en §12 prime sur cette section)

Ce qui reste vrai avec le compte de secours (les deux règles « demandés au moment du besoin » et « jamais plus d'une
heure » sont remplacées par §12, D1) :
- **`youtube.com` seulement** (le wiki yt-dlp ne demande que ceux-là ; ceux de `google.com` ouvrent tout le compte
  Google : courrier, Drive). Permission d'hôte et validation côté logiciel limitées à ce domaine.
- L'extension envoie une **liste structurée** (domaine, nom, valeur, chemin, `secure`, `httpOnly`, expiration,
  `hostOnly`) ; le logiciel valide chaque champ (refuse tabulations et retours à la ligne) et écrit lui-même le fichier
  au format de yt-dlp.
- Chaque essai qui en a besoin reçoit une copie en clair (yt-dlp réécrit le fichier qu'on lui donne), **effacée sur
  tous les chemins** : succès, échec, annulation, panique, « Quitter » ; et balayée au démarrage. **Mise à jour du
  lot 3 (revue automatique)** : cette copie est dans `%LOCALAPPDATA%\YTD\cookies-essai` (profil Windows de David),
  **plus dans `.ytd-en-cours`**, qui peut être sur un disque partagé ou externe ; créée de façon exclusive. Le plafond
  de 3 essais par heure est gardé dans la mémoire (il survit à un redémarrage). La copie réécrite par yt-dlp est jetée :
  les cookies gardés ne sont pas « tournés » (à revoir avec David selon l'essai ⑪). Les cookies sont **demandés au moment du
  besoin** à l'extension, par la connexion que tient le service worker : jamais d'envoi à chaque ajout.
- Le logiciel ne lance jamais d'essai avec des cookies de plus d'une heure : il en redemande des frais.
- Plafond : 3 essais avec cookies par heure au plus, tous projets confondus.

### 6.6 Les outils extérieurs

- **yt-dlp** : `%LOCALAPPDATA%\YTD\outils\yt-dlp.exe`, installé par l'installeur. Mise à jour **une fois par jour,
  seulement quand rien ne tourne** : copie de la version actuelle en `.bak` **avant** `yt-dlp -U` (qui remplace le
  fichier sur place), nouveaux départs bloqués pendant la mise à jour, retour à la version gardée si la nouvelle ne
  répond plus à `--version`. Bouton « Vérifier ». Le cache yt-dlp est vidé au démarrage, comme aujourd'hui.
- **ffmpeg, ffprobe, Node** : **résolus en chemin complet au démarrage** et affichés dans les réglages. Constat sur le
  PC : `where ffmpeg` trouve d'abord un `C:\Windows\System32\ffmpeg.exe`, puis le ffmpeg 7.1.1 de WinGet, et
  `ffprobe` n'existe que chez WinGet. Le logiciel retient le **premier ffmpeg qui possède `hevc_nvenc` et un ffprobe
  à côté**, et l'essai L0-⑥ vérifie ce choix depuis un lancement par Windows (pas seulement depuis un terminal).
- **Arguments de référence** : la liste d'arguments de `server.js` est **figée dans les tests** (sélecteur de format,
  `--merge-output-format mkv`, `--fixup detect_or_warn`, `--print after_move:filepath`, `--encoding utf-8`,
  `--js-runtimes node`, `--sleep-requests 1`, plan de conversion). Chaque écart voulu est nommé dans le test :
  cookies conditionnels, champs `channel` et `live_status`, modèle de sortie, et **retrait du `--user-agent`
  Chrome/120 figé** (incohérent avec des cookies de Brave ; yt-dlp choisit le sien).

## 7. Les garanties à prouver (G1…G16)

Chaque garantie a un test qui **échoue si on casse le code** (mutation au point d'appel).

| # | Garantie | Preuve |
|---|---|---|
| G1 | Seule l'extension déclarée parle au relais ; un autre compte ne peut pas ouvrir le tube ; le relais ne parle qu'au vrai YTD. | Une extension d'un autre identifiant reçoit « forbidden » ; client du tube sous un autre compte refusé ; relais lancé avec une autre origine → s'arrête ; faux serveur de tube → le relais n'envoie rien. |
| G2 | Un message invalide est refusé sans rien lancer ; un identifiant valide commençant par `-` est accepté et jamais passé seul à yt-dlp. | Tests de validation (`;`, `&`, `..`, guillemets, 10 et 12 caractères, `-abcdefghij`) ; test de construction des arguments. |
| G3 | Jamais plus de N téléchargements ni plus d'une préparation, **y compris après un redémarrage et un « Réessayer »**. | Simulation de 6 vidéos traversant pause, reprise, redémarrage simulé et réessai : compteurs maximaux observés. |
| G4 | Seul un fichier vérifié est rangé ; un fichier partiel n'apparaît jamais dans le dossier du projet. | Arrêt brutal pendant la préparation → dossier vide, reprise au redémarrage ; sortie tronquée avec code 0 → refusée par la vérification. |
| G5 | Rien n'est jamais écrasé dans le dossier d'un projet. | Fichier posé à la main au même nom ; collision de casse (`Titre.mp4` / `titre.mp4`) ; même titre ×3. |
| G6 | Les noms sont toujours acceptés par Windows et le chemin complet reste sous la limite. | Caractères interdits, noms réservés, point final, emoji coupé, titre de 300 caractères, dossier profond, titre vide → `youtube_<id>`. |
| G7 | La file survit à un redémarrage sans doublon ni perte. | Rechargement à chaque état ; arrêt entre rangement et écriture de l'état → `rangee`, pas de `(2)` ; écriture de l'état interrompue → `.bak`. |
| G8 | `sources.txt` liste exactement les vidéos citées du projet, une fois chacune. | Ranger, retirer du projet (D2), ajouter deux fois la même → contenu attendu nommé dans le test. |
| G9 | Aucun cookie ne se retrouve dans le journal, `etat.json`, un fichier restant, ni le dépôt. | **Cas de test adverse** : une valeur sentinelle traverse toute la chaîne (réception, essai, échec, annulation, plantage simulé), puis on la cherche partout ; crochet de commit. |
| G10 | Aucun yt-dlp, ffprobe ni ffmpeg ne survit au logiciel ni à l'annulation. | Job Object : arrêt brutal du logiciel → plus aucun processus enfant ; annulation pendant la fusion. |
| G11 | La recette de téléchargement ne dérive pas. | Arguments de référence figés, écarts nommés. |
| G12 | Une seule instance ; le relais ne réveille jamais la fenêtre ; le lancement avec Windows ne l'ouvre pas. | Test du verrou ; lancement en mode relais ; lancement avec l'argument de démarrage. |
| G13 | Le logiciel n'efface rien hors de `.ytd-en-cours` et ne suit aucun lien. | Lien symbolique et jonction posés dans `.ytd-en-cours` → la cible reste intacte. |
| G14 | Aucun chemin ne vient de l'extension. | Le contrat n'a aucun champ chemin ; un champ inconnu est refusé. |
| G15 | Une version de protocole inconnue donne un message clair des deux côtés. | `v: 2` → `erreur {code: version}`, affichée dans le popup. |
| G16 | Une demande rejouée (même `id`) n'est jamais traitée deux fois. | `ajouter` envoyé deux fois → une seule ligne. |

## 8. Les lots (réordonnés après la relecture)

| Lot | Contenu | Fin de lot |
|---|---|---|
| **Avant tout** | `.gitignore` et crochet de commit (cookies, `.pem`, journaux, exports d'essai). | Commit. |
| **L0 — essais** (≈ 1 j de grille) | ① Quelle clé de registre Brave lit-il ? ② Lecture des cookies `httpOnly` de `youtube.com` dans Brave. ③ `connectNative` depuis le service worker, qui reste vivant. ④ Le logiciel lancé par le relais survit à la fermeture du popup et de Brave. ⑤ La fenêtre « Nouveau projet » du logiciel passe devant Brave quand l'extension la demande. ⑥ Chemins de ffmpeg, ffprobe et node depuis un lancement par Windows. ⑦ Pause puis reprise d'une vraie 4K. ⑧ Notification Windows depuis un exécutable non empaqueté. ⑨ Identifiant d'extension stable avec `key`. ⑩ Tableau Slint à lignes sur mesure avec vignettes. | Tableau des résultats ajouté ici. **Si ①, ③ ou ④ échoue, on s'arrête et on en reparle.** |
| **L1 — le cœur** | Projets, file, tableau d'états §6.3, persistance (`.bak`, version), noms, doublons, `sources.txt`, validation des messages. Sans interface. | G2, G5 à G8, G13, G14, G16. |
| **L2 — la liaison, de bout en bout** | Relais, tube protégé, instance unique, service worker, `etat` / `ajouter` / `lancer` de l'extension jusqu'au cœur (sans téléchargement réel). **Revue de confidentialité et de robustesse n° 1** (liaison), puis vérification après corrections. Node n'est plus lancé à partir d'ici. | G1, G12, G15 ; une vidéo ajoutée depuis Brave apparaît dans la file. |
| **L3 — le moteur** | yt-dlp / ffmpeg : essais §6.3, simultanéité, pause, annulation, réessai, vérification, Job Objects, espace disque, disque débranché, cookies du compte de secours (chiffrés), journal. **Revue n° 2** (cookies et processus), puis vérification. | G3, G4, G9 à G11 ; une vraie 4K rangée. |
| **L4 — l'extension** | Popup (A à F), bouton « Ajouter » de la page, `creer_projet`, `creer_projet_autre_dossier`, `choisir_actif`. | Les 6 situations reproduites dans Brave. |
| **L5 — la fenêtre** | Fenêtre principale, Nouveau projet, sources, réglages, icône, notifications regroupées, « Tout mettre en pause », mise à jour de yt-dlp. | Rendus comparés à la maquette. |
| **L6 — livraison** | Installeur (registre, démarrage avec Windows, outils), README, **passe de relecture finale**, banc par David sur un vrai projet ; retrait de `backend/` et de `backend/cookies.txt` **après son accord**. | Banc David. |

### 8.1 Résultats du lot 0 (28/12/2026, 02 h 28 → 03 h 00)

Code d'essai jetable dans `essais/l0/` : programme `hote` (relais, logiciel, fenêtre, outils, notification,
cookies DPAPI), extension `extension`, tableau Slint `tableau`, scripts `installer-essai.ps1` /
`desinstaller-essai.ps1` (clés HKCU seulement). Journal et fichiers d'essai : `%LOCALAPPDATA%\YTD-essais\`.

| # | Question | Résultat | Preuve |
|---|---|---|---|
| ① | Quelle clé de registre Brave lit-il ? | ✅ **`HKCU\Software\Google\Chrome\NativeMessagingHosts`**. La clé `BraveSoftware\Brave-Browser` n'est **pas** lue. | Même programme déclaré sous deux noms, un par clé : seul celui de la clé Chrome a démarré. |
| ② | Cookies `httpOnly` du compte de secours dans la fenêtre privée, valides après sa fermeture | ✅ 23 cookies `youtube.com` (dont 14 `httpOnly`) lus dans le magasin privé, chiffrés DPAPI (4,5 Ko). Fenêtre fermée, yt-dlp ouvre la liste « J'aime » (`list=LL`) ; sans cookies, YouTube répond « la liste n'existe pas ». | Journal 02 h 48 et 02 h 50 ; copie en clair effacée. |
| ③ | `connectNative` depuis le service worker, qui reste vivant | ✅ 29 échanges en 12 min, dont 7 min popup fermé, même service worker (pas de redémarrage). | Heure de départ du service worker identique dans chaque réponse. |
| ④ | Le logiciel lancé par le relais survit au popup et à Brave | ✅ Le relais est dans le job de Brave (`IsProcessInJob` vrai) ; le logiciel lancé avec `CREATE_BREAKAWAY_FROM_JOB` + `DETACHED_PROCESS`, entrées/sorties nulles, n'y est pas. Brave quitté : le relais s'arrête, le logiciel continue. | Battements après 02 h 55 min 49 s, plus aucun `brave.exe`. |
| ⑤ | La fenêtre « Nouveau projet » passe devant Brave | ✅ Devant dans les trois variantes, sans rien de spécial (B). `AllowSetForegroundWindow` est **refusé** au relais (accès refusé) et inutile ; `--parent-window` vaut `0` quand la liaison vient du service worker (inutilisable). | `GetForegroundWindow` = la fenêtre dès l'ouverture ; confirmé à l'œil par David. |
| ⑥ | Chemins de ffmpeg, ffprobe, node depuis un lancement par Windows | ✅ Retenu : ffmpeg 7.1.1 de WinGet (`hevc_nvenc` + ffprobe à côté), pas celui de System32. ⚠️ Lancé par l'Explorateur, une entrée **relative** du PATH fait trouver `ffmpeg.exe` dans le dossier courant. | Lancement par raccourci via `explorer.exe`. |
| ⑦ | Pause puis reprise d'une vraie 4K | ✅ Arrêt brutal à 165 551 587 octets, reprise « Resuming download at byte 165551587 », fichier final de la même taille (942 927 341 o) et de la même durée (313,78 s). ⚠️ `yt-dlp.exe` = **deux processus** (lanceur + travailleur) : tuer le lanceur seul laisse le travailleur finir. | VP9 2160p60, débit mesuré ≈ 100 Mo/s. |
| ⑧ | Notification Windows depuis un exécutable non empaqueté | ✅ Notification WinRT avec une identité `HKCU\Software\Classes\AppUserModelId\<id>` (nom affiché), **sans raccourci**. | Vue par David. |
| ⑨ | Identifiant d'extension stable avec `key` | ✅ `padgpenildahhcohgoicobmgcmgniocp`, calculé d'avance, affiché par Brave, accepté par `allowed_origins`. Clé privée hors du dépôt (`%LOCALAPPDATA%\YTD-essais\cle-extension.pem`), utile seulement pour empaqueter. | Liaison acceptée. |
| ⑩ | Tableau Slint à lignes sur mesure avec vignettes | ✅ Slint 1.18.1, `ListView` de 300 lignes (vignette, titre, chaîne, état, barre, bouton) : défilement fluide, vignettes affichées, titres coupés par « … ». | Vu par David. |
| ⑪ | yt-dlp avec ces cookies 24 h plus tard | ❌ **Échec, constaté en vrai le 29/12 à 13 h 29** : cookies du compte de secours envoyés le 28/12 à 13 h 29 (fenêtre privée) ; 24 h plus tard YouTube bloque la connexion (« confirme que tu n'es pas un robot », vérifié sans cookies sur 2 vidéos), YTD essaie avec le compte de secours → **cookies refusés**, effacés, « connecte le compte de secours ». | Décision (c) « pas de rotation » **à rouvrir** avec David. |

**Ce que ça change pour la suite**
- **L2** : le vrai logiciel se déclare sous la clé **Chrome** (une seule clé). Le relais lance le logiciel hors du job
  de Brave, entrées/sorties nulles. La fenêtre « Nouveau projet » n'a besoin d'aucune autorisation spéciale.
- **L3** : arrêt d'un téléchargement = **arbre entier** (Job Object, G10), jamais le seul `yt-dlp.exe`. La reprise
  par `.part` marche : la pause peut être un arrêt brutal suivi d'une relance. Le PATH est lu en n'acceptant que les
  entrées **absolues**. yt-dlp 2026.12 résout les défis JS avec **deno** s'il le trouve : à noter dans les réglages.
  yt-dlp réécrit le fichier `--cookies` en fin de course : décider en L3 si les cookies remis à jour sont
  rechiffrés (rotation). **Décision de David (28/12) : pas de rotation**, la copie remise à jour par yt-dlp est
  effacée après chaque essai ; à rouvrir seulement si l'essai ⑪ montre que les cookies expirent trop vite.
- **L4** : le bouton « Fermer la fenêtre privée » de l'essai n'a pas donné de retour certain (David n'est pas sûr
  qu'elle se soit fermée ; l'erreur était masquée) : la vraie extension journalise l'erreur et la montre.
- **L5/L6** : notifications par identité `AppUserModelId` déclarée par l'installeur — **remplacées le 28/12 par les
  toasts de YTD** (David : « on contrôle 100 % », cliquables).

## 9. Risques et limites

| Risque | Ce qui arrive | Parade |
|---|---|---|
| **Sanction du compte YouTube** (le wiki yt-dlp avertit qu'un compte utilisé ainsi peut être suspendu, temporairement ou définitivement) | Perte du compte de secours (boîte de spam) ; le compte principal n'est jamais utilisé | D1 : compte de secours dédié ; premier essai toujours sans cookies ; 3 essais avec cookies par heure au plus. |
| Brave ne lit aucune des deux clés | Pas de liaison | L0-① ; repli : port local protégé par un secret partagé (moins propre). |
| Rotation des cookies de la session | Cookies refusés | Cookies demandés au moment du besoin, jamais plus d'une heure. |
| YouTube change encore ses protections | Erreurs de téléchargement | yt-dlp mis à jour chaque jour, messages clairs, « Réessayer ». |
| Trop de requêtes | Blocage temporaire | 2 à la fois par défaut, `--sleep-requests 1`. |
| NVENC indisponible pendant un export Resolve | Préparation impossible | Décision D3. |
| Un mauvais ffmpeg est trouvé (celui de System32) | Conversion impossible | Choix du ffmpeg qui possède `hevc_nvenc`, chemin affiché. |
| Dépôt public | Fuite d'un fichier sensible | `.gitignore` et crochet de commit avant le lot 0, rien de sensible dans le dépôt. |
| Programme déjà installé sur la session | Peut parler au relais | Limite assumée (§6.1). |

## 10. Hors périmètre

Version Mac (plus tard) ; autres sites que YouTube ; playlists entières ; comparaison avec la timeline Resolve (plus
tard, noté) ; embarquer ffmpeg et Node ; Chrome Web Store.

## 11. Réponses de David du 28/12 (pour mémoire)

- Q1 → « YouTube Downloader », YTD. · Q2 → les vidéos restent toujours sur le disque. · Q3 → « Ajouter », directement
  au projet actif. · Q4 → « TERMINÉS » replié en bas, rouvrable.
- Maquette : nouveau projet par un petit **+** à droite de « PROJETS » ; « TERMINÉS » en rubrique repliable comme
  « PROJETS ».

## 12. Décisions qui restent à David

- **D1 — Les cookies (constat le plus important de Fable).** Utiliser les cookies de ta session Brave expose ton
  compte, donc ta chaîne, à une suspension (avertissement officiel de yt-dlp). Trois choix :
  - **a. Désactivés par défaut** (proposition) : le logiciel télécharge sans cookies, ce qui suffit pour les vidéos
    publiques ; en cas de blocage, il **te demande** s'il peut utiliser tes cookies pour cette vidéo. Un interrupteur
    dans les réglages permet de les autoriser tout le temps.
  - **b. Compte secondaire** : un compte YouTube sans valeur, connecté dans un profil Brave séparé ; l'extension n'y
    lit que celui-là. Plus sûr, un peu plus de mise en place.
  - **c. Automatiques sur ton compte**, comme demandé au départ, en connaissance de cause.
- **D2 — Nettoyer la liste** : « Masquer les rangées » (la vidéo reste dans les sources) et « Retirer du projet » (pour
  une vidéo finalement non utilisée : elle sort des sources ; le fichier reste) — deux gestes distincts, d'accord ?
- **D3 — Si la carte graphique refuse la conversion** → **décidé le 28/12 : a.** attendre et réessayer tout seul
  plus tard (toutes les 10 min, la vidéo affiche « carte graphique occupée — nouvel essai à hh:mm »).
- **Méthode** → **décidé le 28/12 : MOYEN — CONDUIT avec deux revues de lot** (« pour la méthode, ça me va »).
- **D1 → décidé le 28/12 : compte de secours, en arrière-plan.** Ses chaînes sont toutes rattachées à son compte
  Google principal (elles partagent ses cookies) : on utilise **un autre compte Google**, une adresse Gmail qu'il ne
  garde que pour le spam (une chaîne n'est pas nécessaire, un compte Google suffit pour regarder YouTube). Il accepte
  le risque résiduel : si Google sanctionne ce compte, c'est cette boîte de spam qui est touchée, pas son compte
  principal.
  - **Connexion, une fois** : Réglages → « Connecter le compte de secours » → l'extension ouvre une **fenêtre privée**
    Brave sur la page de connexion Google ; David s'y connecte avec l'adresse de secours ; l'extension lit les
    cookies `youtube.com` **du magasin de cookies de la fenêtre privée**, les transmet au logiciel, puis ferme la
    fenêtre. La session n'est plus jamais ouverte dans le navigateur, donc YouTube ne fait pas tourner ses cookies
    (méthode recommandée par le wiki yt-dlp).
  - **Conséquences sur §6.5** : les cookies du **compte principal ne sont jamais lus** ; la permission d'hôte reste
    `youtube.com` seul ; l'extension doit être **autorisée en navigation privée** (réglage Brave, une fois). Les
    cookies du compte de secours sont **gardés sur disque**, chiffrés par Windows pour l'utilisateur (DPAPI), dans
    `%LOCALAPPDATA%\YTD\` ; en clair seulement dans la copie d'essai, effacée sur tous les chemins. « Demander au
    moment du besoin » et « jamais plus d'une heure » ne s'appliquent plus : à la place, quand YouTube refuse ces
    cookies (expirés), la vidéo passe en erreur « reconnecte le compte de secours » avec le bouton, et le logiciel
    cesse de les utiliser jusque-là.
  - Toujours vrai : premier essai **sans** cookies ; plafond de 3 essais avec cookies par heure ; « Effacer » dans les
    réglages ; la barre d'état dit « Compte de secours : connecté le jj/mm » ou « non connecté ».
  - **Lot 0** : ② devient « l'extension, autorisée en navigation privée, lit les cookies `httpOnly` de `youtube.com`
    dans le magasin de la fenêtre privée, et la fermeture de la fenêtre ne les invalide pas » ; + ⑪ yt-dlp
    télécharge une vidéo avec ces cookies 24 h plus tard.
- **D2 → décidé le 28/12 : un seul geste, « Retirer du projet »** — la vidéo sort de la liste **et** de
  `sources.txt` ; le fichier reste sur le disque. Pas de « Masquer les rangées » : l'onglet « En cours » suffit
  pour y voir clair.

## 13. Mode d'exécution — proposition (révisée)

La relecture a fait grossir le chantier : machine à états complète, liaison à trois pièces, pièces neuves
(notifications, tube, Job Objects, tableau à vignettes). L'estimation de la v1 (5 à 7 h) était optimiste.

| | LOURD — DÉLÉGUÉ | **MOYEN — CONDUIT** | LÉGER — COURT |
|---|---|---|---|
| taille en grille | ≈ 7 j | ≈ 7 j | inadapté |
| **durée réelle attendue** | ≈ 12 à 15 h | **≈ 9 à 12 h**, en plusieurs séances | — |
| coût du tier max (Fable) | ≈ 16 relectures (≈ 2 M jetons) | **≈ 2 revues de lot + passe finale + 1 passe bornée (≈ 800 k à 1 M jetons)** | — |
| coût de la conduite | ≈ 600 k jetons | ≈ 600 à 800 k jetons (une compaction probable) | — |
| risque principal | plan sur-spécifié très long à écrire | un défaut de conception vu tard | — |
| ce que coûte ce risque | budget Fable de la semaine en grande partie consommé | une reprise de lot (≈ 1 à 2 h) | — |
| chances d'aboutir sans reprise de conception | ≈ 75 % | **≈ 75 %** | — |

**Recommandation : MOYEN — CONDUIT, avec deux revues de lot** — la taille pousserait vers LOURD — DÉLÉGUÉ, mais le
risque vit aux coutures (extension ↔ relais ↔ logiciel, cookies), qu'un relecteur unique voit d'un coup, et Fable est
un budget rare. Les deux revues placées après la liaison (L2) et après le moteur (L3) attrapent les défauts de
conception avant que les lots suivants ne s'empilent dessus. Le lot 0 lève les inconnues avant tout code de
production.
**Sur quoi reposent les pourcentages** : estimation de jugement, 2 chantiers comparables (Kéo Ordinateur, Kéo Mac,
`releve-keo.md`) ; aucun n'avait de liaison à trois pièces. ⏳ **Choix de David.**

⚙️ **Réglages, étape par étape** (méthode recommandée)

| Étape | Modèle | Effort |
|---|---|---|
| Lot 0 (essais avec David devant le PC) | `/model opus` | `/effort medium` |
| Lots 1 à 5 (code en TDD) | `/model opus` | `/effort high` |
| Revues n° 1 et n° 2, passe finale, passe bornée | sous-agents Fable | `xhigh` |
| Lot 6 et banc | `/model opus` | `/effort medium` |

⏱️ **Horloge de début : 28/12/2026, 02 h 28** (go de David après la compaction ; méthode MOYEN — CONDUIT choisie).
