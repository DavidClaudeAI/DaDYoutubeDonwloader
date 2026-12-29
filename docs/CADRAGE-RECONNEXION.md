# Cadrage — reconnexion du compte de secours en un clic (29/12/2026)

**Début : 29/12 à 13 h 56.** Décidé avec David le 29/12 après l'essai ⑪ en échec (les cookies du compte de secours
n'ont pas tenu 24 h ; cadrage du gestionnaire de file §8.1).

## Le besoin

Quand YouTube bloque et que les cookies du compte de secours ont expiré, David voyait l'erreur dans YTD mais devait
aller dans l'extension › Réglages › Connecter › « J'ai fini ». Trop long. Et le plafond de 3 essais par heure faisait
échouer les vidéos suivantes alors que le compte venait d'être reconnecté.

## Ce qui est décidé

1. **Fenêtre de reconnexion dans YTD** (maquette planche 6) : par-dessus la liste assombrie, tant que des vidéos
   attendent la connexion ; « Plus tard » la ferme (elle revient si une autre vidéo se met à attendre, ou par le lien
   « Reconnecter › » de chaque ligne). Elle se referme seule quand les cookies arrivent.
2. **Option A (David)** : YTD ouvre lui-même une fenêtre privée de Brave (`brave.exe --incognito`, chemin lu dans
   « App Paths ») sur la page Google, qui revient sur `https://www.youtube.com/?ytd_secours=1`. L'extension envoie les
   cookies à ce retour et ferme la fenêtre. Marche même Brave fermé ; aucun nouveau message de YTD vers l'extension.
   **Code à usage unique** (relecture du 29/12) : chaque clic tire 128 bits (`BCryptGenRandom`), gardés en mémoire
   seulement (jamais sur le disque) pendant 15 min ; l'adresse revient sur `?ytd_secours=<code>` et l'extension
   renvoie le code avec les cookies. Le logiciel refuse un envoi automatique sans le bon code, expiré ou déjà servi :
   une fenêtre privée ouverte par David (compte principal compris) ne peut rien déclencher. L'extension exige aussi
   que la fenêtre ait été, à sa naissance, la seule fenêtre privée et sans session YouTube, et qu'elle le soit encore
   à l'envoi ; YTD ouvre toujours une nouvelle fenêtre (`--new-window`). Un code ne sert qu'à une tentative. Le parcours manuel du popup (« J'ai fini ») est inchangé.
3. **Nouvel état « attend la connexion »** (`attend_connexion`) au lieu d'« erreur » : la vidéo garde l'essai 3 et
   repart seule à la réception des cookies (même écriture que la connexion).
4. **Plafond : 10 essais par heure** (David). Atteint : la vidéo reste « en attente » avec l'heure du prochain essai
   libre, sans erreur.
5. **Un essai avec des cookies refusés ne compte plus** dans le plafond (rendu).

## Mode d'exécution

Comparé le 29/12 : moyen-conduit (recommandé, ≈ 3-4 h, ≈ 400 k jetons de conduite + ≈ 120 k de relecture), lourd-délégué
(≈ 5-6 h, ≈ 300 k de relectures, inutile à cette taille), léger-court (déconseillé : touche aux cookies du compte).
**Choisi : moyen-conduit**, une relecture de confidentialité et de robustesse à la fin.

## Limites connues

- Slint ne floute pas un fond : la liste est assombrie derrière la fenêtre.
- L'extension doit être autorisée en navigation privée ; sinon rien ne se passe, et YTD le suggère au bout de 3 min.
