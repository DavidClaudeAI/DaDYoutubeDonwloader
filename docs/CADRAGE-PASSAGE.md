# Cadrage — ne télécharger qu'un passage de la vidéo

> Validé par David le 29/12. À lancer après la fusion de la reconnexion en un clic, sur sa propre branche.

## Ce que ça fait

Sous la vidéo YouTube, à côté de « ＋ Ajouter », deux boutons : **⇤ Début** et **Fin ⇥**. Chacun retient la position
de lecture du moment et l'affiche (« Début 12:34 »). « Ajouter » envoie alors le passage :

| Marques | Ce qui est téléchargé |
|---|---|
| aucune | toute la vidéo (comme aujourd'hui) |
| début seul | du début marqué à la fin de la vidéo |
| fin seule | du tout début à la fin marquée |
| les deux | le passage entre les deux |

But : une vidéo d'1 h 30 dont on veut 5 s se télécharge et se convertit en quelques secondes.

## Décisions de David (29/12)

1. Un « × » efface les deux marques ; recliquer un bouton déplace sa marque à la position actuelle.
2. Après « Ajouter », les marques s'effacent.
3. Même vidéo, autre passage = nouvelle ligne ; même vidéo, même passage = « déjà présente ».
4. Les boutons « ＋ Ajouter » de la page de recherche restent sans marques (toujours la vidéo entière).

Aussi : changer de vidéo efface les marques ; une fin avant le début est refusée avec un message ; un direct en cours
grise les boutons.

## Visuel

`[＋ Ajouter]  [⇤ Début 12:34]  [Fin 12:39 ⇥]  ×` — un bouton marqué passe en couleur. Dans la liste de YTD :
« Titre · 12:34 → 12:39 ». Nom du fichier : « Titre [12m34-12m39].mp4 » (jamais d'écrasement de la vidéo entière).
Maquette : planche 7 de `design/maquette.pen`, avant le code.

## Essai réel (29/12, 17 h 55, avant tout code)

Vidéo libre de 10 min (4K AV1), `--download-sections "*300-309"` :
- format préféré (vidéo + son séparés) et repli (`b`, un seul format) : fichier coupé **par copie avec une liste de
  montage** — les images d'avant le début sont gardées pour décoder mais marquées « à ignorer », et **le temps 0 du
  fichier = le début demandé** (ffprobe : `start_time` 0, paquets négatifs marqués D, 120 images décodées sans erreur
  sur les 2 premières secondes). Durées exactes (9,0 s).
- vitesse : 9 s en 5 à 13 s ; 120 s de 4K en 75 s (≈ 1,6 × le temps réel) — ffmpeg télécharge plus lentement que le
  téléchargeur natif.
- ffmpeg écrit `time=hh:mm:ss.xx` pendant la récupération : progression possible (`--downloader-args "ffmpeg:-progress
  pipe:1 -nostats"` → `out_time_us=` sur la sortie de yt-dlp, essai confirmé).
- **Piège trouvé avec la vraie recette** : en `.mkv` (`--merge-output-format mkv`), pas de liste de montage — l'image
  part de l'image clé précédente (son à 1,384 s, durée 12,4 s au lieu de 11). **Un passage est donc récupéré en
  `.mp4`** : temps 0 = début demandé pour les deux formats (préféré AV1 + AAC, repli H.264 + AAC), durées 11,0 / 11,1 s ;
  coupe réencodée `-ss 2 -t 5` → 5,000 s, et première image identique à celle de la vidéo à 300 s (PSNR 46 dB, contre
  23 dB pour l'image 0,5 s plus loin).

## Règles (relecture Fable du 29/12 + essai)

1. **Temps de référence** : dans la source coupée, 0 = début demandé − marge (marge bornée à 0). Garde-fou : si la
   durée de la source ≈ durée de la vidéo entière (repli de yt-dlp sans coupe, ou règle 9), on coupe en temps absolu.
   L'écart se calcule à chaque préparation, jamais gardé.
2. **Un passage est toujours réencodé** (hevc_nvenc, même si l'image pourrait être copiée) : seule une conversion coupe
   à l'image près, et la liste de montage n'est pas lue par tous les logiciels de montage. `-ss` avant `-i`, `-t durée`.
   Sans NVENC : même erreur qu'aujourd'hui.
3. **Durée attendue** = fin − début (début seul : durée − début ; fin seule : fin) : progression et vérification du
   fichier final ; tolérance 0,5 s pour un passage.
4. **Marques en secondes entières** (début arrondi vers le bas, fin vers le haut) ; début 0 = pas de début ; fin ≥
   durée = pas de fin. Clé de doublon = vidéo + projet + passage, aussi pour la relance d'une ligne annulée.
5. **Bornes** : passage d'au moins 1 s ; début < durée ; refus clair à l'étape informations sinon.
6. **Protocole** : `debut` / `fin` facultatifs, `VERSION` inchangée ; un logiciel plus ancien refuse le champ → la
   page affiche « mets YouTube Downloader à jour ». `background.js` relaie les deux champs.
7. **Extension** : lecteur `#movie_player video.html5-main-video` ; boutons grisés pendant une pub, un direct, une
   première ; pas de marques sur les Shorts ; marques liées au `videoId` (pas au bouton), effacées au changement de
   vidéo ; après « Ajouter », effacées seulement sur `ajoutee` / `deja_presente` (gardées si le logiciel est fermé).
8. **Nommage** : suffixe réservé dans le budget du nom, ajouté après la coupe du titre : `[12m34-12m39]`,
   `[1h02m34-1h02m39]`, `[12m34-fin]`, `[debut-12m39]`.
9. **Long passage** : si le passage couvre plus de la moitié de la vidéo, téléchargement entier (plus rapide) puis
   coupe à la préparation (règle 1, temps absolu).
10. **Taille et place disque** proratisées à la durée du passage ; colonne durée = durée du passage.
11. **Pause** : un passage reprend de zéro (pas de reprise partielle). Motifs d'erreur de ffmpeg (« 403 Forbidden »,
    « Server returned 403 ») ajoutés au repli.
12. **Popup** « déjà présente / forcer » : reste par vidéo seule (forcer ajoute la vidéo entière) — accepté.
13. Mémoire v3 : test « v2 relue → pas de passage » ; un retour à l'ancien logiciel dira « version plus récente ».
14. Marge fixe de 2 s, aucun réglage.

**Relecture du code (29/12)** :
- Bornes de la section calculées à un seul endroit (`Passage::section_bornes`) : argument de yt-dlp, coupe, taille,
  progression.
- Source reconnue à sa durée (la plus proche de la section ou de la vidéo entière) ; ni l'une ni l'autre → retéléchargée.
- Tolérance de 2 s quand le passage va jusqu'au bout (durée YouTube arrondie), 0,5 s sinon.
- Son réencodé aussi pour un passage (coupé au même instant que l'image).
- Écart accepté : « Début 9:00 » et « Début 9:00 + Fin au bout de la vidéo » font deux lignes (la durée n'est pas
  connue à l'ajout).

## Technique (fichiers)

- `extension/page.js`, `extension/background.js` : les boutons lisent `currentTime` du lecteur ; `ajouter` envoie `debut` / `fin` (secondes,
  facultatifs).
- `coeur/protocole.rs` : validation (nombres finis ≥ 0, fin > début) ; `Ligne.passage` ; format de mémoire 3.
- Doublons : clé = vidéo + passage.
- `recette.rs` : yt-dlp `--download-sections "*début-fin"` avec 2 s de marge de chaque côté (coupe rapide aux images
  clés) ; ffmpeg recoupe exactement pendant la conversion (règles 1 et 2). Progression sur la durée du
  passage. Doc de yt-dlp vérifiée (Context7) au moment de coder.

## Limites

- « Fin seule » gagne moins que « Début » : le début du fichier se télécharge quand même.
- La coupe par sections dépend des formats servis par YouTube : essai réel tôt.

## Mode d'exécution

| Méthode | Durée | Coût |
|---|---|---|
| **Directe en session (recommandée)** | ≈ 1 h 30 + relecture | modéré, sans T1 |
| Moyen-conduit (+ relecture par un agent) | ≈ 1 h 45 | un peu plus |
| Orchestrée (sous-agents) | surdimensionnée pour 4-5 fichiers | plus cher, pas plus rapide |

Confiance : 80 % après l'essai réel (Fable disait 60 % avant). Durée revue : ≈ 2 h 30. **Début du code : 29/12 18 h 05.**
