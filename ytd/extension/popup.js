// YouTube Downloader — popup (situations A à F de la maquette). Il ne parle QU'au service worker : une réponse ne
// dépend jamais du popup, qui peut se fermer à tout moment (cadrage §6.1).

const $ = (id) => document.getElementById(id);
const VUES = ["vue-ajout", "vue-ajoutee", "vue-deja", "vue-fermee", "vue-cassee", "vue-reglages"];
const NOUVEAU = "__nouveau__";

let etat = null; // dernière réponse `etat` du logiciel
let video = null; // { videoId, titre, chaine } de l'onglet ouvert

function montrer(vue) {
  for (const v of VUES) $(v).hidden = v !== vue;
}

function message(texte) {
  $("message").hidden = !texte;
  $("message").textContent = texte || "";
}

function pastille(classe, texte) {
  $("pastille").className = `pastille ${classe}`;
  $("pastille-texte").textContent = texte;
}

// Un service worker en train de redémarrer peut faire échouer l'envoi : on le dit au lieu de rester sur « … ».
const envoyer = (cmd, champs = {}) =>
  chrome.runtime.sendMessage({ cmd, ...champs }).catch((e) => ({ type: "liaison_cassee", liaison: "reconnexion", detail: e.message }));

const MESSAGES = {
  aucun_projet_actif: "Aucun projet actif : crée ou choisis un projet.",
  projet_inconnu: "Ce projet n'existe plus dans le logiciel.",
  projet_termine: "Ce projet est terminé : rouvre-le dans le logiciel.",
  video_invalide: "Ce n'est pas une vidéo YouTube.",
  nom_vide: "Donne un nom au projet.",
  nom_pris: "Un projet porte déjà ce nom.",
  dossier_impossible: "Le dossier du projet ne peut pas être créé (dossier des montages réglé dans le logiciel ?).",
  memoire_non_ecrite: "Le logiciel n'a pas pu enregistrer (disque plein ?) : réessaie.",
  cookies_non_gardes: "Le logiciel n'a pas pu garder le compte de secours : réessaie.",
  prive_non_autorise:
    "Autorise d'abord l'extension en navigation privée : brave://extensions › YouTube Downloader › Détails.",
  fenetre_privee_deja_ouverte:
    "Ferme d'abord toutes les fenêtres privées de Brave : elles partagent les mêmes cookies, et ceux de ton compte principal ne doivent pas être pris.",
  session_privee_existante:
    "Une session YouTube privée existe déjà : ferme toutes les fenêtres privées, puis recommence.",
  fenetre_privee_absente: "La fenêtre privée de connexion n'est plus ouverte : clique « Connecter ».",
  pas_connecte: "Tu n'es pas encore connecté dans la fenêtre privée.",
  fermeture_impossible: "Connecté, mais la fenêtre privée n'a pas pu se fermer : ferme-la toi-même.",
  delai_depasse: "Pas de réponse du logiciel : vérifie la liste dans la fenêtre de YouTube Downloader.",
  domaine_refuse: "Ces cookies ne sont pas ceux de YouTube : rien n'a été gardé.",
  cookies_invalides: "Cookies illisibles : reconnecte-toi dans une nouvelle fenêtre privée.",
  liaison_cassee: "La liaison avec le logiciel est coupée : relance YouTube Downloader.",
  logiciel_ferme: "YouTube Downloader est fermé : lance-le depuis le menu Démarrer.",
  logiciel_injoignable: "YouTube Downloader ne répond pas : quitte-le depuis l'icône près de l'horloge, puis relance-le.",
  commande_refusee: "Commande refusée.",
};

function texteErreur(r) {
  return MESSAGES[r?.code] || MESSAGES[r?.type] || r?.message || "Erreur inattendue.";
}

// ─── Lecture de l'onglet ───

function idDepuisUrl(url) {
  try {
    const u = new URL(url);
    if (!["www.youtube.com", "youtube.com", "m.youtube.com"].includes(u.hostname)) return null;
    const court = u.pathname.match(/^\/(?:shorts|live)\/([A-Za-z0-9_-]{11})/);
    const id = court ? court[1] : u.searchParams.get("v");
    return id && /^[A-Za-z0-9_-]{11}$/.test(id) ? id : null;
  } catch {
    return null;
  }
}

async function lireOnglet() {
  const [onglet] = await chrome.tabs.query({ active: true, currentWindow: true });
  const videoId = onglet?.url ? idDepuisUrl(onglet.url) : null;
  if (!videoId) return null;
  let infos = {};
  try {
    infos = (await chrome.tabs.sendMessage(onglet.id, { cmd: "infos" })) || {};
  } catch {
    // Page pas encore prête : on se contente de l'identifiant.
  }
  return { videoId, titre: infos.titre || onglet.title?.replace(/ - YouTube$/, "") || videoId, chaine: infos.chaine || "" };
}

function afficherVideo() {
  $("video").hidden = !video;
  if (!video) return;
  $("titre").textContent = video.titre;
  $("chaine").textContent = video.chaine;
  $("vignette").style.backgroundImage = `url("https://i.ytimg.com/vi/${video.videoId}/mqdefault.jpg")`;
}

// ─── Les situations ───

function projetsOuverts() {
  return (etat?.projets || []).filter((p) => !p.termine);
}

function projetChoisi() {
  return projetsOuverts().find((p) => p.id === $("projet").value);
}

function remplirProjets() {
  const s = $("projet");
  s.replaceChildren();
  for (const p of projetsOuverts()) s.add(new Option(p.nom, p.id, false, p.id === etat.actif));
  s.add(new Option("Nouveau projet…", NOUVEAU));
  if (!etat.actif || !projetsOuverts().some((p) => p.id === etat.actif)) s.value = projetsOuverts()[0]?.id ?? NOUVEAU;
}

function majAjout() {
  const nouveau = $("projet").value === NOUVEAU;
  $("nouveau").hidden = !nouveau;
  $("ajouter").hidden = nouveau || !video;
  const p = projetChoisi();
  if (p) {
    $("ajouter").textContent = `Ajouter à ${p.nom}`;
    $("compte").textContent = `${p.en_cours} en cours dans ce projet · le dernier projet choisi est retenu`;
  } else {
    $("compte").textContent = "";
  }
  if (nouveau) majDossierPropose();
}

function majDossierPropose() {
  const nom = $("nom").value.trim();
  const montages = etat?.montages;
  $("dossier-propose").textContent = montages
    ? `${montages}\\${nom || "…"}`
    : "Règle d'abord le dossier des montages dans le logiciel, ou choisis un autre dossier.";
  $("creer").textContent = video ? "Créer et ajouter la vidéo" : "Créer le projet";
  $("creer").disabled = !nom;
}

function dateCourte(secondes) {
  const d = new Date(secondes * 1000);
  return `${d.toLocaleDateString("fr-FR", { day: "2-digit", month: "2-digit" })} à ${d.toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" })}`;
}

const ETATS = {
  rangee: "Rangée",
  en_attente: "En attente",
  informations: "Informations en cours",
  telechargement: "En téléchargement",
  telechargee: "Téléchargée, en attente de conversion",
  preparation: "En conversion",
  verification: "En vérification",
  en_pause: "En pause",
  erreur: "En erreur",
  projet_injoignable: "En attente du disque",
  attend_connexion: "En attente de la connexion du compte de secours",
};

function situationDeja(r, nomProjet) {
  montrer("vue-deja");
  $("deja-titre").textContent = `Déjà dans ${nomProjet}`;
  $("deja-date").textContent = `${ETATS[r.etat] || r.etat} — le ${dateCourte(r.date)}.`;
}

function situationAjoutee(r, nomProjet) {
  montrer("vue-ajoutee");
  $("ajoutee-titre").textContent = `Ajoutée à ${nomProjet}`;
  $("ajoutee-position").textContent = `${r.position === 1 ? "1ʳᵉ" : `${r.position}ᵉ`} dans la file. Tu peux fermer ce popup.`;
  const p = (etat?.projets || []).find((x) => x.id === r.projetId);
  $("ajoutee-dossier").textContent = p ? `Elle sera rangée dans ${p.dossier}` : "";
}

function situationCassee(r) {
  pastille("ko", "liaison");
  montrer("vue-cassee");
  const liaison = r.liaison;
  if (r.type === "logiciel_injoignable") {
    $("cassee-titre").textContent = "Le logiciel ne répond pas";
    $("cassee-detail").textContent =
      "YouTube Downloader ne répond pas, ou un autre programme occupe sa liaison. Quitte-le depuis l'icône près de l'horloge, puis relance-le.";
  } else if (liaison === "introuvable") {
    $("cassee-titre").textContent = "Logiciel non installé";
    $("cassee-detail").textContent =
      "L'extension ne trouve pas YouTube Downloader sur ce PC : lance son installeur, puis redémarre Brave.";
  } else if (liaison === "interdit") {
    $("cassee-titre").textContent = "Accès refusé par le logiciel";
    $("cassee-detail").textContent =
      "L'installation de YouTube Downloader ne reconnaît pas cette extension : réinstalle le logiciel.";
  } else {
    $("cassee-titre").textContent = "Liaison coupée";
    $("cassee-detail").textContent = `${MESSAGES.delai_depasse} ${r.detail || ""}`.trim();
  }
}

async function charger() {
  message("");
  video = await lireOnglet();
  afficherVideo();
  const r = await envoyer("etat", video ? { videoId: video.videoId } : {});
  if (r.type === "etat") {
    etat = r;
    pastille("ok", "connecté");
    remplirProjets();
    montrer("vue-ajout");
    majAjout();
    const deja = r.video;
    if (video && deja && deja.projetId === $("projet").value) {
      situationDeja(deja, projetChoisi()?.nom || "ce projet");
    }
  } else if (r.type === "logiciel_ferme") {
    pastille("ferme", "fermé");
    montrer("vue-fermee");
    $("lancer").textContent = video ? "Le lancer et ajouter la vidéo" : "Le lancer";
  } else if (r.type === "erreur" && r.code === "version") {
    pastille("ko", "version");
    montrer("vue-cassee");
    $("cassee-titre").textContent = "Versions différentes";
    $("cassee-detail").textContent = "Le logiciel et l'extension n'ont pas la même version : mets les deux à jour.";
  } else {
    situationCassee(r);
  }
}

async function ajouter(forcer = false) {
  const p = projetChoisi();
  if (!p || !video) return;
  message("");
  $("ajouter").disabled = true;
  const r = await envoyer("ajouter", { videoId: video.videoId, projetId: p.id, forcer });
  $("ajouter").disabled = false;
  if (r.type === "ajoutee") situationAjoutee(r, p.nom);
  else if (r.type === "deja_presente") situationDeja(r, p.nom);
  else if (r.type === "liaison_cassee" || r.type === "logiciel_ferme" || r.type === "logiciel_injoignable") charger();
  else message(texteErreur(r));
}

// ─── Événements ───

$("projet").addEventListener("change", async () => {
  message("");
  const id = $("projet").value;
  if (id !== NOUVEAU) {
    const r = await envoyer("choisir_actif", { projetId: id });
    if (r.type !== "ok") message(texteErreur(r));
    else etat.actif = id;
    const deja = etat.video;
    montrer("vue-ajout");
    if (video && deja && deja.projetId === id) situationDeja(deja, projetChoisi()?.nom || "ce projet");
  }
  majAjout();
});

$("nom").addEventListener("input", majDossierPropose);
$("ajouter").addEventListener("click", () => ajouter(false));
$("forcer").addEventListener("click", () => {
  montrer("vue-ajout");
  ajouter(true);
});

$("creer").addEventListener("click", async () => {
  message("");
  $("creer").disabled = true;
  const r = await envoyer("creer_projet", { nom: $("nom").value.trim(), videoId: video?.videoId });
  $("creer").disabled = false;
  if (r.type !== "projet_cree") return message(texteErreur(r));
  const nom = $("nom").value.trim();
  if (r.video_ajoutee) {
    montrer("vue-ajoutee");
    $("ajoutee-titre").textContent = `Projet « ${nom} » créé, vidéo ajoutée`;
    $("ajoutee-position").textContent = "Tu peux fermer ce popup.";
    $("ajoutee-dossier").textContent = `Elle sera rangée dans ${r.dossier}`;
  } else {
    await charger();
  }
});

$("autre-dossier").addEventListener("click", async () => {
  const r = await envoyer("creer_projet_autre_dossier", { nom: $("nom").value.trim(), videoId: video?.videoId });
  if (r.type === "ok") window.close();
  else message(texteErreur(r));
});

$("lancer").addEventListener("click", async () => {
  message("");
  $("lancer").disabled = true;
  $("lancer").textContent = "Démarrage…";
  const r = await envoyer("lancer");
  $("lancer").disabled = false;
  if (r.type !== "etat") return situationCassee(r);
  await charger();
  if (video && $("projet").value !== NOUVEAU && $("vue-deja").hidden) ajouter(false);
});

$("ouvrir").addEventListener("click", async () => {
  const r = await envoyer("ouvrir");
  if (r.type === "ok") window.close();
  else if (r.type === "logiciel_ferme") charger();
  else message(texteErreur(r));
});

$("reglages").addEventListener("click", () => {
  message("");
  montrer("vue-reglages");
  const le = etat?.secours_connecte_le;
  $("secours-etat").textContent = le
    ? `Connecté le ${dateCourte(le)}. Utilisé seulement si YouTube bloque. Ton compte principal n'est jamais lu.`
    : "Non connecté.";
});
$("retour").addEventListener("click", charger);

$("secours-connecter").addEventListener("click", async () => {
  const r = await envoyer("connecter_secours");
  message(r.type === "ok" ? "" : texteErreur(r));
});

$("secours-fini").addEventListener("click", async () => {
  const r = await envoyer("envoyer_secours");
  if (r.type === "ok" || r.code === "fermeture_impossible") {
    $("secours-etat").textContent = "Connecté à l'instant. Utilisé seulement si YouTube bloque.";
    message(r.type === "ok" ? "" : texteErreur(r));
  } else {
    message(texteErreur(r));
  }
});

charger();
