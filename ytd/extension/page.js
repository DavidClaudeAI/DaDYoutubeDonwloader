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

async function cliquer(evenement) {
  // Seul un vrai clic de David compte : un script de la page ne peut pas déclencher un ajout (revue n° 1).
  if (!evenement.isTrusted) return;
  evenement.preventDefault();
  evenement.stopPropagation();
  const videoId = videoIdCourante();
  if (!videoId) return;
  const bouton = document.getElementById(ID_BOUTON);
  if (bouton) bouton.disabled = true;
  let r;
  try {
    r = await chrome.runtime.sendMessage({ cmd: "ajouter_actif", videoId });
  } catch {
    r = { type: "erreur", code: "extension_rechargee" };
  }
  if (bouton) bouton.disabled = false;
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
}

// YouTube change de vidéo sans recharger la page : on réinjecte à chaque navigation.
document.addEventListener("yt-navigate-finish", () => {
  document.getElementById(ID_BOUTON)?.remove();
  setTimeout(injecter, 800);
});
// Filet si l'événement de YouTube manque : au plus une vérification toutes les 500 ms.
let attente = null;
new MutationObserver(() => {
  if (attente) return;
  attente = setTimeout(() => {
    attente = null;
    if (videoIdCourante() && !visible(document.getElementById(ID_BOUTON))) injecter();
  }, 500);
}).observe(document.documentElement, { childList: true, subtree: true });
injecter();
