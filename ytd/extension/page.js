// YouTube Downloader — script de la page YouTube : le bouton « Ajouter » (au projet actif) et un petit message sur
// la page. Il ne parle qu'au service worker, qui ne lui permet que « liaison », « etat » et « ajouter_actif ».
// Aucun contenu de la page n'est envoyé ailleurs que dans l'extension.

const ID_BOUTON = "ytd-ajouter";

function videoIdCourante() {
  const court = location.pathname.match(/^\/shorts\/([A-Za-z0-9_-]{11})/);
  const id = court ? court[1] : new URLSearchParams(location.search).get("v");
  return id && /^[A-Za-z0-9_-]{11}$/.test(id) ? id : null;
}

// Titre et chaîne, demandés par le popup.
function infosPage() {
  const titre =
    document.querySelector("h1.ytd-watch-metadata yt-formatted-string")?.textContent?.trim() ||
    document.querySelector("ytd-reel-video-renderer[is-active] h2 yt-formatted-string")?.textContent?.trim() ||
    "";
  const chaine =
    document.querySelector("ytd-channel-name#channel-name a")?.textContent?.trim() ||
    document.querySelector("ytd-reel-video-renderer[is-active] ytd-channel-name a")?.textContent?.trim() ||
    "";
  return { titre, chaine };
}

chrome.runtime.onMessage.addListener((req, expediteur, repondre) => {
  if (expediteur.id !== chrome.runtime.id || req?.cmd !== "infos") return false;
  repondre(infosPage());
  return false;
});

function annoncer(texte, genre = "ok") {
  document.getElementById("ytd-message")?.remove();
  const m = document.createElement("div");
  m.id = "ytd-message";
  m.className = `ytd-message ytd-${genre}`;
  m.textContent = texte;
  document.body.appendChild(m);
  setTimeout(() => m.remove(), 5000);
}

// Bouton sous la vidéo ouverte : avec le passage marqué, s'il appartient bien à cette vidéo.
function cliquer(evenement) {
  const videoId = videoIdCourante();
  if (!videoId) return;
  const passage = marques.video === videoId ? { debut: marques.debut, fin: marques.fin } : {};
  ajouter(evenement, videoId, document.getElementById(ID_BOUTON), passage);
}

// ─── Marques « Début » / « Fin » d'un passage (cadrage `docs/CADRAGE-PASSAGE.md`, planche 7) ───
//
// Les marques sont liées à l'identifiant de la vidéo, pas aux boutons (que YouTube peut faire retirer puis reposer) :
// changer de vidéo les efface. Secondes entières : début arrondi vers le bas, fin vers le haut.

const ID_MARQUES = "ytd-marques";
let marques = { video: null, debut: null, fin: null };

function lecteur() {
  return document.querySelector("#movie_player video.html5-main-video");
}

// Pas de marque pendant une pub (le temps serait celui de la pub), un direct ou une première, ni sur les Shorts.
function marquesIndisponibles() {
  const v = lecteur();
  const joueur = document.getElementById("movie_player");
  return (
    !v ||
    location.pathname.startsWith("/shorts/") ||
    joueur?.classList.contains("ad-showing") ||
    !Number.isFinite(v.duration) ||
    !!joueur?.querySelector(".ytp-live")
  );
}

function horloge(s) {
  const h = Math.floor(s / 3600);
  const m = Math.floor(s / 60) % 60;
  const se = String(s % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${se}` : `${m}:${se}`;
}

function effacerMarques() {
  marques = { video: null, debut: null, fin: null };
  afficherMarques();
}

function afficherMarques() {
  const bloc = document.getElementById(ID_MARQUES);
  if (!bloc) return;
  const [debut, fin, effacer] = bloc.children;
  const aMoi = marques.video === videoIdCourante();
  const d = aMoi ? marques.debut : null;
  const f = aMoi ? marques.fin : null;
  // N'écrire que ce qui change : une écriture, même identique, réveillerait l'observateur de la page sans fin
  // (relecture du 29/12).
  const ecrire = (el, texte) => {
    if (el.textContent !== texte) el.textContent = texte;
  };
  ecrire(debut, d === null ? "⇤ Début" : `⇤ Début ${horloge(d)}`);
  ecrire(fin, f === null ? "Fin ⇥" : `Fin ${horloge(f)} ⇥`);
  debut.classList.toggle("ytd-marquee", d !== null);
  fin.classList.toggle("ytd-marquee", f !== null);
  effacer.hidden = d === null && f === null;
  const off = marquesIndisponibles();
  debut.disabled = off;
  fin.disabled = off;
  bloc.title = off ? "Marques indisponibles pendant une pub, un direct ou une première" : "";
}

function marquer(evenement, laquelle) {
  if (!evenement.isTrusted) return;
  evenement.preventDefault();
  evenement.stopPropagation();
  const videoId = videoIdCourante();
  const v = lecteur();
  if (!videoId || !v || marquesIndisponibles()) return;
  if (marques.video !== videoId) marques = { video: videoId, debut: null, fin: null };
  const t = v.currentTime;
  if (laquelle === "debut") {
    const d = Math.floor(t);
    if (marques.fin !== null && marques.fin <= d) return annoncer("Le début doit venir avant la fin marquée.", "attention");
    marques.debut = d;
  } else {
    const f = Math.ceil(t);
    if (f === 0) return annoncer("La fin doit venir après le tout début de la vidéo.", "attention");
    if (marques.debut !== null && f <= marques.debut) return annoncer("La fin doit venir après le début marqué.", "attention");
    marques.fin = f;
  }
  afficherMarques();
}

function blocMarques() {
  const bloc = document.createElement("span");
  bloc.id = ID_MARQUES;
  bloc.className = "ytd-marques";
  const bouton = (classe, titre, action) => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = classe;
    b.title = titre;
    b.addEventListener("click", action);
    bloc.appendChild(b);
    return b;
  };
  bouton("ytd-marque", "Marquer le début du passage à télécharger (position de lecture)", (e) => marquer(e, "debut"));
  bouton("ytd-marque", "Marquer la fin du passage à télécharger (position de lecture)", (e) => marquer(e, "fin"));
  const x = bouton("ytd-effacer", "Effacer les marques", (e) => {
    if (!e.isTrusted) return;
    e.preventDefault();
    e.stopPropagation();
    effacerMarques();
  });
  x.textContent = "×";
  return bloc;
}

// Ajoute une vidéo au projet actif. `bouton` est désactivé pendant la demande ; sur un résultat de recherche, il
// devient « ✓ Ajoutée » une fois la vidéo dans le projet.
async function ajouter(evenement, videoId, bouton, passage = {}) {
  // Seul un vrai clic de David compte : un script de la page ne peut pas déclencher un ajout (revue n° 1).
  if (!evenement.isTrusted) return;
  evenement.preventDefault();
  evenement.stopPropagation();
  if (bouton) bouton.disabled = true;
  let r;
  try {
    r = await chrome.runtime.sendMessage({ cmd: "ajouter_actif", videoId, ...passage });
  } catch {
    r = { type: "erreur", code: "extension_rechargee" };
  }
  if (bouton) bouton.disabled = false;
  if (bouton?.classList.contains(CLASSE_RESULTAT) && (r.type === "ajoutee" || r.type === "deja_presente")) {
    marquerAjoutee(bouton);
  }
  // Marques effacées une fois la vidéo dans le projet ; gardées si le logiciel est fermé ou sans projet actif.
  if (bouton?.id === ID_BOUTON && (r.type === "ajoutee" || r.type === "deja_presente")) effacerMarques();
  const projet = r.projetNom ? ` à ${r.projetNom}` : "";
  switch (r.type) {
    case "ajoutee":
      // La confirmation est le toast de YouTube Downloader (banc du 28/12). Notifications coupées dans le logiciel
      // (`toast` faux) : la page garde sa confirmation, sinon le clic resterait sans réponse (relecture du 28/12).
      if (r.toast === false) return annoncer(`Ajoutée${projet} — ${rang(r.position)} dans la file`);
      return;
    case "deja_presente":
      return annoncer(`Déjà dans le projet${projet}`, "attention");
    case "logiciel_ferme":
      return annoncer("YouTube Downloader est fermé : ouvre le popup de l'extension pour le lancer.", "attention");
    default:
      if (r.code === "aucun_projet_actif") {
        return annoncer("Aucun projet actif : ouvre le popup de l'extension pour en créer un.", "attention");
      }
      if (r.code === "extension_rechargee") return annoncer("L'extension a été mise à jour : recharge la page.", "erreur");
      if (r.code === "passage_invalide") return annoncer("Passage refusé : la fin doit venir après le début.", "attention");
      // Un logiciel plus ancien ne connaît pas les marques (« champ inconnu »).
      if (r.code === "message_invalide" && (passage.debut != null || passage.fin != null)) {
        return annoncer("Mets YouTube Downloader à jour pour télécharger un passage.", "attention");
      }
      return annoncer("YouTube Downloader ne répond pas : ouvre le popup de l'extension.", "erreur");
  }
}

function rang(n) {
  return n === 1 ? "1ʳᵉ" : `${n}ᵉ`;
}

// Un élément affiché (YouTube garde dans la page d'anciens blocs cachés qui portent les mêmes noms).
function visible(el) {
  return !!el && el.getClientRects().length > 0;
}

// L'emplacement des boutons sous la vidéo. La page en contient trois qui portent le même nom, dont deux cachés :
// on ne prend que celui qui est affiché, sinon le bouton peut atterrir dans un bloc invisible (banc du 28/12).
function emplacement() {
  const candidats = [
    ...document.querySelectorAll("ytd-watch-metadata #top-level-buttons-computed"),
    ...document.querySelectorAll("#top-level-buttons-computed"),
    ...document.querySelectorAll("ytd-reel-video-renderer[is-active] #actions"),
  ];
  return candidats.find(visible) || null;
}

// Poses du bouton pour la vidéo en cours : si YouTube le cache aussitôt, on s'arrête au bout de 5 essais au lieu de le
// reposer toutes les 500 ms sans fin (relecture du 28/12).
let poses = { video: null, nombre: 0 };

function injecter() {
  const videoId = videoIdCourante();
  if (!videoId) return;
  const existant = document.getElementById(ID_BOUTON);
  if (existant && visible(existant)) return;
  const cible = emplacement();
  if (!cible) return;
  if (poses.video !== videoId) poses = { video: videoId, nombre: 0 };
  if (poses.nombre >= 5) return;
  poses.nombre += 1;
  // Un bouton resté dans un bloc caché est retiré, puis reposé au bon endroit.
  existant?.remove();
  const b = document.createElement("button");
  b.id = ID_BOUTON;
  b.className = "ytd-bouton";
  b.type = "button";
  b.title = "Ajouter au projet actif de YouTube Downloader";
  b.textContent = "＋ Ajouter";
  b.addEventListener("click", cliquer);
  cible.insertBefore(b, cible.firstChild);
  document.getElementById(ID_MARQUES)?.remove();
  if (!location.pathname.startsWith("/shorts/")) {
    b.after(blocMarques());
    afficherMarques();
  }
}

// ─── Page de recherche : un bouton « ＋ Ajouter » sur chaque vidéo (maquette, planche 5) ───

const CLASSE_RESULTAT = "ytd-bouton-resultat";

function surRecherche() {
  return location.pathname === "/results";
}

// L'identifiant d'une vidéo d'après le lien de son titre. Seules les vidéos ordinaires (`/watch?v=`) en ont un : les
// Shorts (`/shorts/`), chaînes, playlists et publicités n'ont pas ce lien ou pas ce bloc, et restent sans bouton.
function videoIdDuLien(lien) {
  const m = (lien?.getAttribute("href") || "").match(/^\/watch\?v=([A-Za-z0-9_-]{11})(?:&|$)/);
  return m ? m[1] : null;
}

function marquerAjoutee(bouton) {
  bouton.classList.add("ytd-ajoutee");
  bouton.textContent = "✓ Ajoutée";
  bouton.disabled = true;
}

// Pose le bouton sur la ligne de la chaîne de chaque vidéo. YouTube réutilise les blocs d'une recherche à l'autre :
// un bouton qui ne porte plus l'identifiant de sa vidéo est remplacé.
function injecterResultats() {
  if (!surRecherche()) return;
  for (const resultat of document.querySelectorAll("ytd-search ytd-video-renderer")) {
    const videoId = videoIdDuLien(resultat.querySelector("a#video-title"));
    const ligne = resultat.querySelector("#channel-info");
    const existant = ligne?.querySelector(`.${CLASSE_RESULTAT}`);
    if (existant && existant.dataset.video === videoId) continue;
    existant?.remove();
    if (!videoId || !ligne) continue;
    const b = document.createElement("button");
    b.className = `ytd-bouton ${CLASSE_RESULTAT}`;
    b.type = "button";
    b.dataset.video = videoId;
    b.title = "Ajouter au projet actif de YouTube Downloader";
    b.textContent = "＋ Ajouter";
    b.addEventListener("click", (e) => {
      // YouTube peut avoir réutilisé ce bloc pour une autre vidéo sans que le bouton ait encore été remplacé (après une
      // nouvelle recherche) : le clic ne vaut que si le titre mène toujours à la vidéo du bouton (relecture du 29/12).
      if (videoIdDuLien(resultat.querySelector("a#video-title")) !== videoId) {
        e.preventDefault();
        e.stopPropagation();
        return injecterResultats();
      }
      ajouter(e, videoId, b);
    });
    // Le bloc entier mène à la vidéo : le clic sur le bouton ne doit pas l'ouvrir.
    b.addEventListener("mousedown", (e) => e.stopPropagation());
    ligne.appendChild(b);
  }
}

// YouTube change de vidéo sans recharger la page : on réinjecte à chaque navigation.
document.addEventListener("yt-navigate-finish", () => {
  document.getElementById(ID_BOUTON)?.remove();
  document.getElementById(ID_MARQUES)?.remove();
  if (marques.video !== videoIdCourante()) effacerMarques();
  setTimeout(() => {
    injecter();
    injecterResultats();
  }, 800);
});
// Filet si l'événement de YouTube manque, et résultats chargés en défilant : au plus une vérification toutes les
// 500 ms.
let attente = null;
new MutationObserver(() => {
  if (attente) return;
  attente = setTimeout(() => {
    attente = null;
    if (videoIdCourante() && !visible(document.getElementById(ID_BOUTON))) injecter();
    // Filet : changement de vidéo sans l'événement de YouTube ; et état des marques (pub, direct) tenu à jour.
    if (marques.video !== null && marques.video !== videoIdCourante()) effacerMarques();
    else afficherMarques();
    injecterResultats();
  }, 500);
}).observe(document.documentElement, { childList: true, subtree: true });
// État « pub / direct » des marques : vérifié chaque seconde tant que les boutons sont là (une pub démarre sans
// forcément changer la page).
setInterval(() => {
  if (document.getElementById(ID_MARQUES)) afficherMarques();
}, 1000);
injecter();
injecterResultats();
