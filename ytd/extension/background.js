// YouTube Downloader (YTD) — service worker : le SEUL point de liaison avec le logiciel (cadrage §6.1).
//
// Il ouvre `connectNative` au démarrage et la garde : la connexion maintient le service worker en vie (essai L0-③).
// Le popup et la page lui parlent par messages internes ; une réponse ne dépend jamais du popup, qui peut se fermer
// à tout moment. Contrat v1 (cadrage §6.2) : chaque demande porte `v`, un `id` unique et un `type`.
// Rien de ce qui passe ici n'est journalisé (pas de console.log du contenu des messages).

const HOTE = "com.ytd.youtube_downloader";
const VERSION = 1;
const ATTENTES = [1000, 2000, 5000, 30000]; // reconnexion : 1 s, 2 s, 5 s, puis 30 s
const DELAI_REPONSE = 15000;

let port = null;
let tentative = 0;
let minuterie = null;
// "connectee" | "reconnexion" | "introuvable" | "interdit"
let liaison = "reconnexion";
let detailLiaison = "";
let compteur = 0;
// id → { message, resoudre, minuterie, rejouer }
const enAttente = new Map();

function nouvelId() {
  compteur += 1;
  return `${Date.now().toString(36)}-${compteur}-${Math.random().toString(36).slice(2, 8)}`;
}

function classerDeconnexion(message) {
  const m = (message || "").toLowerCase();
  if (m.includes("not found")) return "introuvable";
  if (m.includes("forbidden")) return "interdit";
  return "reconnexion";
}

function connecter() {
  clearTimeout(minuterie);
  minuterie = null;
  try {
    port = chrome.runtime.connectNative(HOTE);
  } catch (e) {
    port = null;
    liaison = classerDeconnexion(e.message);
    detailLiaison = e.message;
    planifier();
    return;
  }
  port.onMessage.addListener(recevoir);
  port.onDisconnect.addListener(() => {
    const message = chrome.runtime.lastError?.message || "";
    port = null;
    liaison = classerDeconnexion(message);
    detailLiaison = message;
    // Les demandes en vol sans réponse : celles qui sont rejouables le seront avec le même id (idempotence).
    for (const [id, a] of enAttente) {
      if (!a.rejouer) {
        clearTimeout(a.minuterie);
        enAttente.delete(id);
        a.resoudre({ type: "liaison_cassee", liaison, detail: detailLiaison });
      }
    }
    planifier();
  });
  // Une réponse prouvera que la liaison marche ; on rejoue ce qui attendait.
  liaison = "connectee";
  detailLiaison = "";
  for (const a of enAttente.values()) {
    if (a.rejouer) port.postMessage(a.message);
  }
}

function planifier() {
  if (minuterie) return;
  const attente = ATTENTES[Math.min(tentative, ATTENTES.length - 1)];
  tentative += 1;
  minuterie = setTimeout(connecter, attente);
}

function recevoir(reponse) {
  tentative = 0;
  liaison = "connectee";
  const a = reponse && enAttente.get(reponse.id);
  if (!a) return;
  if (reponse.type === "demarrage_en_cours") {
    // `lancer` : une seconde réponse suivra (l'état, ou logiciel_injoignable après 10 s).
    clearTimeout(a.minuterie);
    a.minuterie = setTimeout(() => expirer(reponse.id), DELAI_REPONSE);
    a.demarrage = true;
    return;
  }
  clearTimeout(a.minuterie);
  enAttente.delete(reponse.id);
  a.resoudre(reponse);
}

function expirer(id) {
  const a = enAttente.get(id);
  if (!a) return;
  enAttente.delete(id);
  a.resoudre({ type: "delai_depasse", liaison, detail: detailLiaison });
}

// Envoie une demande au logiciel et rend sa réponse. `rejouer` : à renvoyer avec le même id après une reconnexion.
function demander(type, champs = {}, rejouer = false) {
  return new Promise((resoudre) => {
    const id = nouvelId();
    const message = { v: VERSION, id, type, ...champs };
    const a = { message, resoudre, rejouer, minuterie: setTimeout(() => expirer(id), DELAI_REPONSE) };
    enAttente.set(id, a);
    if (port) {
      try {
        port.postMessage(message);
      } catch {
        // Le port vient de tomber : onDisconnect s'occupe de la suite.
      }
    } else if (!rejouer) {
      clearTimeout(a.minuterie);
      enAttente.delete(id);
      resoudre({ type: "liaison_cassee", liaison, detail: detailLiaison });
      planifier();
    }
  });
}

// ─── Compte de secours (D1) : connexion une fois, dans une fenêtre privée ───

const CHAMPS_COOKIE = ["domain", "name", "value", "path", "secure", "httpOnly", "expirationDate", "hostOnly"];
let fenetreSecours = null;

async function ouvrirConnexionSecours() {
  if (!(await chrome.extension.isAllowedIncognitoAccess())) {
    return { type: "erreur", code: "prive_non_autorise" };
  }
  const url = "https://accounts.google.com/ServiceLogin?service=youtube&continue=" +
    encodeURIComponent("https://www.youtube.com/");
  const w = await chrome.windows.create({ incognito: true, url, focused: true });
  fenetreSecours = w.id;
  return { type: "ok" };
}

async function envoyerCookiesSecours() {
  // Seulement le magasin de LA fenêtre privée ouverte par l'extension, jamais un autre.
  if (fenetreSecours === null) return { type: "erreur", code: "fenetre_privee_absente" };
  const onglets = (await chrome.tabs.query({ windowId: fenetreSecours })).map((t) => t.id);
  const magasins = await chrome.cookies.getAllCookieStores();
  const prive = magasins.find((m) => m.id !== "0" && m.tabIds.some((t) => onglets.includes(t)));
  if (!prive) return { type: "erreur", code: "fenetre_privee_absente" };
  const liste = (await chrome.cookies.getAll({ domain: "youtube.com", storeId: prive.id }))
    .map((c) => Object.fromEntries(CHAMPS_COOKIE.filter((k) => k in c).map((k) => [k, c[k]])));
  if (!liste.some((c) => c.name === "SAPISID" || c.name === "__Secure-3PSID")) {
    return { type: "erreur", code: "pas_connecte" };
  }
  const r = await demander("cookies_secours", { liste });
  if (r.type === "ok") await fermerConnexionSecours();
  return r;
}

async function fermerConnexionSecours() {
  if (fenetreSecours === null) return { type: "ok" };
  const id = fenetreSecours;
  fenetreSecours = null;
  try {
    await chrome.windows.remove(id);
    return { type: "ok" };
  } catch (e) {
    // L'essai L0 n'avait pas donné de retour certain : l'erreur est rendue au popup, qui l'affiche.
    return { type: "erreur", code: "fermeture_impossible", detail: e.message };
  }
}

// ─── Messages du popup et de la page ───

const VIDEO = /^[A-Za-z0-9_-]{11}$/;
// La page YouTube (script de contenu) n'a droit qu'à ceci ; tout le reste est réservé au popup.
const COMMANDES_PAGE = new Set(["liaison", "etat", "ajouter_actif"]);

function autorise(expediteur, cmd) {
  if (expediteur.id !== chrome.runtime.id) return false;
  const depuisPopup = !expediteur.tab && (expediteur.url || "").startsWith(chrome.runtime.getURL("popup.html"));
  return depuisPopup || (expediteur.tab && COMMANDES_PAGE.has(cmd));
}

chrome.runtime.onMessage.addListener((req, expediteur, repondre) => {
  if (!req || typeof req.cmd !== "string" || !autorise(expediteur, req.cmd)) {
    repondre({ type: "erreur", code: "commande_refusee" });
    return false;
  }
  (async () => {
    const video = typeof req.videoId === "string" && VIDEO.test(req.videoId) ? req.videoId : undefined;
    switch (req.cmd) {
      case "liaison":
        return { liaison, detail: detailLiaison };
      case "etat":
        return demander("etat", video ? { videoId: video } : {});
      case "ajouter":
        if (!video) return { type: "erreur", code: "video_invalide" };
        return demander("ajouter", { videoId: video, projetId: req.projetId, ...(req.forcer ? { forcer: true } : {}) }, true);
      case "ajouter_actif": {
        // Bouton « Ajouter » de la page : au projet actif.
        if (!video) return { type: "erreur", code: "video_invalide" };
        const e = await demander("etat");
        if (e.type !== "etat") return e;
        if (!e.actif) return { type: "erreur", code: "aucun_projet_actif" };
        return demander("ajouter", { videoId: video, projetId: e.actif }, true);
      }
      case "creer_projet":
        return demander("creer_projet", { nom: String(req.nom ?? ""), ...(video ? { videoId: video } : {}) }, true);
      case "ouvrir_nouveau_projet":
        return demander("ouvrir_nouveau_projet", { nom: String(req.nom ?? ""), ...(video ? { videoId: video } : {}) });
      case "choisir_actif":
        return demander("choisir_actif", { projetId: String(req.projetId ?? "") });
      case "ouvrir":
        return demander("ouvrir");
      case "lancer":
        if (!port) connecter();
        return demander("lancer");
      case "connecter_secours":
        return ouvrirConnexionSecours();
      case "envoyer_secours":
        return envoyerCookiesSecours();
      case "fermer_secours":
        return fermerConnexionSecours();
      default:
        return { type: "erreur", code: "commande_inconnue" };
    }
  })().then(repondre, (e) => repondre({ type: "erreur", code: "exception", detail: e.message }));
  return true;
});

connecter();
