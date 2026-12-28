// YTD — lot 0 : service worker d'essai (jetable). Seul point de liaison avec le programme d'essai.
// Essais : ① quelle clé de registre Brave lit, ③ la liaison garde le service worker vivant,
// ④ lancement du « logiciel », ⑤ fenêtre devant Brave, ② cookies de la fenêtre privée.
// Aucune valeur de cookie n'est jamais affichée ni journalisée ici.

const SW_DEBUT = new Date().toLocaleTimeString();
const etat = { swDebut: SW_DEBUT, hotes: {}, pongs: 0, dernierPing: null, bonjour: null, prive: null, derniers: [] };
let port = null;
let fenetrePrivee = null;

function noter(x) {
  etat.derniers.unshift(`${new Date().toLocaleTimeString()} ${x}`);
  etat.derniers.length = Math.min(etat.derniers.length, 15);
}

function connecter(nom) {
  try {
    const p = chrome.runtime.connectNative(nom);
    etat.hotes[nom] = "connexion…";
    p.onMessage.addListener((m) => {
      etat.hotes[nom] = "connecté";
      if (!port) port = p;
      if (m.type === "ping") {
        etat.pongs++;
        etat.dernierPing = m;
        p.postMessage({ type: "pong", n: m.n, sw_debut: SW_DEBUT, hote: nom });
      } else {
        if (m.type === "bonjour") etat.bonjour = m;
        noter(`${nom} → ${JSON.stringify(m)}`);
      }
    });
    p.onDisconnect.addListener(() => {
      etat.hotes[nom] = `déconnecté : ${chrome.runtime.lastError?.message ?? "?"}`;
      if (port === p) port = null;
    });
    p.postMessage({ type: "bonjour", sw_debut: SW_DEBUT, hote: nom });
  } catch (e) {
    etat.hotes[nom] = `exception : ${e.message}`;
  }
}

// ① : le même programme est déclaré sous deux noms, chacun sous UNE seule clé de registre.
connecter("com.ytd.essai_brave"); // HKCU\Software\BraveSoftware\Brave-Browser\NativeMessagingHosts
connecter("com.ytd.essai_google"); // HKCU\Software\Google\Chrome\NativeMessagingHosts

async function lireCookies() {
  const magasins = await chrome.cookies.getAllCookieStores();
  const prive = magasins.find((m) => m.id !== "0");
  if (!prive) return { erreur: "aucun magasin de fenêtre privée (fenêtre fermée, ou extension non autorisée en privé)" };
  const liste = await chrome.cookies.getAll({ domain: "youtube.com", storeId: prive.id });
  const cles = ["SID", "HSID", "SSID", "SAPISID", "__Secure-3PSID", "__Secure-1PSID", "LOGIN_INFO"];
  const resume = {
    magasin: prive.id,
    total: liste.length,
    httpOnly: liste.filter((c) => c.httpOnly).length,
    presents: cles.filter((n) => liste.some((c) => c.name === n)),
    absents: cles.filter((n) => !liste.some((c) => c.name === n)),
  };
  if (port) port.postMessage({ type: "cookies", liste });
  else resume.envoi = "pas de liaison : rien envoyé";
  return resume;
}

chrome.runtime.onMessage.addListener((req, _sender, repondre) => {
  (async () => {
    switch (req.cmd) {
      case "etat":
        etat.prive = await chrome.extension.isAllowedIncognitoAccess();
        return { ...etat, liaison: port ? "oui" : "non" };
      case "lancer_logiciel":
      case "fenetre":
        if (!port) return { erreur: "pas de liaison" };
        port.postMessage({ type: req.cmd, variante: req.variante });
        return { ok: true };
      case "ouvrir_privee": {
        const url = "https://accounts.google.com/ServiceLogin?service=youtube&continue=" +
          encodeURIComponent("https://www.youtube.com/");
        const w = await chrome.windows.create({ incognito: true, url });
        fenetrePrivee = w.id;
        return { ok: true, fenetre: w.id };
      }
      case "lire_cookies":
        return await lireCookies();
      case "fermer_privee":
        if (fenetrePrivee !== null) await chrome.windows.remove(fenetrePrivee).catch(() => {});
        fenetrePrivee = null;
        return { ok: true };
      default:
        return { erreur: "commande inconnue" };
    }
  })().then(repondre, (e) => repondre({ erreur: e.message }));
  return true;
});
