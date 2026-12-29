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
// "connexion" (en attente d'une première réponse) | "connectee" | "reconnexion" | "introuvable" | "interdit"
let liaison = "connexion";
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
  // Seule une réponse prouvera que la liaison marche (`recevoir`) ; on rejoue ce qui attendait.
  liaison = "connexion";
  detailLiaison = "";
  for (const a of enAttente.values()) {
    if (a.rejouer) {
      try {
        port.postMessage(a.message);
      } catch {
        // Le port vient de tomber : onDisconnect s'en occupe.
      }
    }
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
const COOKIES_SESSION = ["SAPISID", "__Secure-3PSID", "SID", "LOGIN_INFO"];

// La fenêtre de connexion est gardée dans le stockage de session : le service worker peut s'endormir pendant que
// David tape son mot de passe (revue n° 1, constat 4).
async function fenetreSecours() {
  return (await chrome.storage.session.get("fenetreSecours")).fenetreSecours ?? null;
}

async function magasinPrive() {
  return (await chrome.cookies.getAllCookieStores()).find((m) => m.id !== "0") ?? null;
}

// Toutes les fenêtres privées partagent UN SEUL magasin de cookies. Pour ne jamais prendre les cookies d'un autre
// compte (le compte principal, par exemple), la connexion n'est ouverte que s'il n'existe aucune fenêtre privée et
// qu'aucun cookie de session YouTube n'est déjà présent dans le magasin privé (revue n° 1, constat 4 ; D1).
async function ouvrirConnexionSecours() {
  if (!(await chrome.extension.isAllowedIncognitoAccess())) {
    return { type: "erreur", code: "prive_non_autorise" };
  }
  const privees = (await chrome.windows.getAll()).filter((w) => w.incognito);
  if (privees.length > 0) return { type: "erreur", code: "fenetre_privee_deja_ouverte" };
  const url = "https://accounts.google.com/ServiceLogin?service=youtube&continue=" +
    encodeURIComponent("https://www.youtube.com/");
  const w = await chrome.windows.create({ incognito: true, url, focused: true });
  const magasin = await magasinPrive();
  if (magasin) {
    const deja = await chrome.cookies.getAll({ domain: "youtube.com", storeId: magasin.id });
    if (deja.some((c) => COOKIES_SESSION.includes(c.name))) {
      await chrome.windows.remove(w.id).catch(() => {});
      return { type: "erreur", code: "session_privee_existante" };
    }
  }
  await chrome.storage.session.set({ fenetreSecours: w.id });
  return { type: "ok" };
}

// Deux chemins. Manuel (« J'ai fini » du popup) : la fenêtre retenue par « Connecter », sans code. Automatique :
// `auto = { jeton, fenetreId }`, la fenêtre de l'onglet marqué, passée en paramètre et JAMAIS écrite dans le stockage
// (relecture n° 2 : un code refusé ne doit rien laisser qu'un « J'ai fini » pourrait ensuite envoyer).
async function envoyerCookiesSecours(auto) {
  const id = auto ? auto.fenetreId : await fenetreSecours();
  if (id === null) return { type: "erreur", code: "fenetre_privee_absente" };
  let fenetre;
  try {
    fenetre = await chrome.windows.get(id);
  } catch {
    if (!auto) await chrome.storage.session.remove("fenetreSecours");
    return { type: "erreur", code: "fenetre_privee_absente" };
  }
  if (!fenetre.incognito) return { type: "erreur", code: "fenetre_privee_absente" };
  // Revue n° 2 : à l'envoi aussi, notre fenêtre doit être la SEULE fenêtre privée (une autre aurait pu s'ouvrir et
  // connecter un autre compte dans le même magasin).
  const privees = (await chrome.windows.getAll()).filter((w) => w.incognito);
  if (privees.length !== 1 || privees[0].id !== id) return { type: "erreur", code: "fenetre_privee_deja_ouverte" };
  const magasin = await magasinPrive();
  if (!magasin) return { type: "erreur", code: "fenetre_privee_absente" };
  const liste = (await chrome.cookies.getAll({ domain: "youtube.com", storeId: magasin.id }))
    .map((c) => Object.fromEntries(CHAMPS_COOKIE.filter((k) => k in c).map((k) => [k, c[k]])));
  if (!liste.some((c) => c.name === "SAPISID" || c.name === "__Secure-3PSID")) {
    return { type: "erreur", code: "pas_connecte" };
  }
  const r = await demander("cookies_secours", auto ? { liste, jeton: auto.jeton } : { liste });
  if (r.type === "ok") {
    if (auto) await chrome.storage.session.set({ fenetreSecours: id }); // pour la refermer
    await fermerConnexionSecours();
    signaler("");
  }
  return r;
}

async function fermerConnexionSecours() {
  const id = await fenetreSecours();
  await chrome.storage.session.remove("fenetreSecours");
  if (id === null) return { type: "ok" };
  try {
    await chrome.windows.remove(id);
    return { type: "ok" };
  } catch (e) {
    // L'essai L0 n'avait pas donné de retour certain : l'erreur est rendue au popup, qui l'affiche.
    return { type: "erreur", code: "fermeture_impossible", detail: e.message };
  }
}

// ─── Envoi automatique (reconnexion en un clic, 29/12) ───
//
// Le logiciel ouvre lui-même une fenêtre privée de Brave sur la page Google, qui revient sur YouTube avec la marque
// `ytd_secours=<code>` une fois la connexion faite. À ce retour, les cookies partent avec le code. Trois verrous :
//  1. le logiciel n'accepte que le code de sa dernière « Reconnecter », encore valide (15 min, une seule fois) ;
//  2. la fenêtre doit avoir été « éligible » à sa naissance : seule fenêtre privée, et aucune session YouTube dans le
//     magasin privé (jamais une session existante, celle du compte principal par exemple) ;
//  3. au moment de l'envoi, elle est toujours la seule fenêtre privée.
// Le logiciel ouvre toujours une NOUVELLE fenêtre (`--new-window`) : si une fenêtre privée existait déjà, la sienne
// n'est ni éligible ni seule, et l'envoi est refusé.
// Un code qui a été refusé ou n'a pas pu partir est brûlé : il ne repart jamais (relecture n° 2).

const CODE = /^[0-9a-f]{32}$/;
let envoiEnCours = false;

async function sessionPriveeVide() {
  const magasin = await magasinPrive();
  if (!magasin) return true;
  const deja = await chrome.cookies.getAll({ domain: "youtube.com", storeId: magasin.id });
  return !deja.some((c) => COOKIES_SESSION.includes(c.name));
}

async function retenirSiEligible(id) {
  const privees = (await chrome.windows.getAll()).filter((w) => w.incognito);
  if (privees.length !== 1 || privees[0].id !== id || !(await sessionPriveeVide())) return;
  const { eligibles = [] } = await chrome.storage.session.get("eligibles");
  if (!eligibles.includes(id)) await chrome.storage.session.set({ eligibles: [...eligibles, id].slice(-5) });
}

chrome.windows.onCreated.addListener((w) => {
  if (w.incognito) retenirSiEligible(w.id);
});

// Brave lancé fermé par le logiciel : la fenêtre peut naître avant que ce service worker écoute. Au réveil, la seule
// fenêtre privée existante est examinée avec les mêmes règles (la page Google n'a encore posé aucune session YouTube).
// Réveil garanti au démarrage du profil (relecture n° 3) : sans écouteur, le worker pourrait ne s'éveiller qu'au retour
// sur YouTube, quand la session existe déjà — la fenêtre ne serait jamais éligible.
chrome.runtime.onStartup.addListener(() => {});
chrome.windows.getAll().then((ws) => {
  const privees = ws.filter((w) => w.incognito);
  if (privees.length === 1) retenirSiEligible(privees[0].id);
});

function signaler(texte) {
  chrome.action.setBadgeBackgroundColor({ color: "#e5484d" });
  chrome.action.setBadgeText({ text: texte ? "!" : "" });
  chrome.action.setTitle({ title: texte ? `YouTube Downloader — ${texte}` : "YouTube Downloader" });
}

const RAISONS = {
  fenetre_privee_deja_ouverte: "compte de secours non envoyé : ferme toutes les fenêtres privées, puis reconnecte depuis YTD",
  non_eligible: "compte de secours non envoyé : ferme toutes les fenêtres privées, puis reconnecte depuis YTD",
  pas_connecte: "compte de secours non envoyé : connexion non terminée, reconnecte depuis YTD",
  fenetre_privee_absente: "compte de secours non envoyé : fenêtre de connexion perdue, reconnecte depuis YTD",
  jeton_refuse: "compte de secours non envoyé : reconnexion expirée, relance-la depuis YTD",
  logiciel_ferme: "compte de secours non envoyé : YouTube Downloader est fermé",
  delai_depasse: "compte de secours non envoyé : YouTube Downloader ne répond pas, reconnecte depuis YTD",
  liaison_cassee: "compte de secours non envoyé : liaison avec YouTube Downloader coupée",
};

chrome.tabs.onUpdated.addListener((_tabId, info, tab) => {
  if (!tab.incognito || info.status !== "complete" || envoiEnCours) return;
  let url;
  try {
    url = new URL(tab.url || "");
  } catch {
    return;
  }
  const jeton = url.searchParams.get("ytd_secours");
  if (url.hostname !== "www.youtube.com" || !CODE.test(jeton || "")) return;
  envoiEnCours = true; // posé avant tout `await` : deux « complete » de suite n'envoient qu'une fois
  (async () => {
    const { brules = [], eligibles = [] } = await chrome.storage.session.get(["brules", "eligibles"]);
    if (brules.includes(jeton)) return;
    // Le code est brûlé dès maintenant : quoi qu'il arrive, il ne servira qu'à cette tentative.
    await chrome.storage.session.set({ brules: [...brules, jeton].slice(-20) });
    const r = eligibles.includes(tab.windowId)
      ? await envoyerCookiesSecours({ jeton, fenetreId: tab.windowId })
      : { type: "erreur", code: "non_eligible" };
    if (r.type !== "ok") {
      const code = r.code ?? r.type;
      signaler(RAISONS[code] || `compte de secours non envoyé (${code})`);
    }
  })()
    .catch((e) => signaler(`compte de secours non envoyé (${e.message})`))
    .finally(() => {
      envoiEnCours = false;
    });
});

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
  const depuisPage = Boolean(expediteur.tab);
  (async () => {
    const video = typeof req.videoId === "string" && VIDEO.test(req.videoId) ? req.videoId : undefined;
    switch (req.cmd) {
      case "liaison":
        return { liaison, detail: detailLiaison };
      case "etat": {
        const e = await demander("etat", video ? { videoId: video } : {});
        // La page n'a besoin ni des dossiers ni du dossier des montages (revue n° 2).
        if (depuisPage && e.type === "etat") {
          return { type: "etat", actif: e.actif, projets: (e.projets || []).map(({ id, nom, termine }) => ({ id, nom, termine })) };
        }
        return e;
      }
      case "ajouter":
        if (!video) return { type: "erreur", code: "video_invalide" };
        return demander("ajouter", { videoId: video, projetId: req.projetId, ...(req.forcer ? { forcer: true } : {}) }, true);
      case "ajouter_actif": {
        // Bouton « Ajouter » de la page : au projet actif.
        if (!video) return { type: "erreur", code: "video_invalide" };
        const e = await demander("etat");
        if (e.type !== "etat") return e;
        if (!e.actif) return { type: "erreur", code: "aucun_projet_actif" };
        const projetNom = (e.projets || []).find((p) => p.id === e.actif)?.nom ?? "";
        // Marques d'un passage : seulement des secondes entières positives, sinon ignorées (le logiciel revalide).
        const marque = (x) => (Number.isInteger(x) && x >= 0 && x <= 360000 ? x : undefined);
        const passage = {};
        if (marque(req.debut) !== undefined) passage.debut = req.debut;
        if (marque(req.fin) !== undefined) passage.fin = req.fin;
        const r = await demander("ajouter", { videoId: video, projetId: e.actif, ...passage }, true);
        return { ...r, projetNom };
      }
      case "creer_projet":
        return demander("creer_projet", { nom: String(req.nom ?? ""), ...(video ? { videoId: video } : {}) }, true);
      case "creer_projet_autre_dossier":
        return demander("creer_projet_autre_dossier", { nom: String(req.nom ?? ""), ...(video ? { videoId: video } : {}) });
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
