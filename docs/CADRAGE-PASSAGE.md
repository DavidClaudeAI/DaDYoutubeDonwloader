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

## Technique

- `extension/page.js` : les boutons lisent `currentTime` du lecteur ; `ajouter` envoie `debut` / `fin` (secondes,
  facultatifs).
- `coeur/protocole.rs` : validation (nombres finis ≥ 0, fin > début) ; `Ligne.passage` ; format de mémoire 3.
- Doublons : clé = vidéo + passage.
- `recette.rs` : yt-dlp `--download-sections "*début-fin"` avec 2 s de marge de chaque côté (coupe rapide aux images
  clés) ; ffmpeg recoupe exactement (`-ss` / `-to`) pendant la conversion existante. Progression sur la durée du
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

Confiance : 85 % (réserve : la coupe par sections de yt-dlp). Heure de début : écrite au go.
