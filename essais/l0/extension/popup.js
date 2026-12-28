// YTD — lot 0 : popup d'essai. Il ne parle qu'au service worker, jamais au programme.
const resultat = document.getElementById("resultat");
const etat = document.getElementById("etat");

for (const b of document.querySelectorAll("button[data-cmd]")) {
  b.addEventListener("click", async () => {
    resultat.textContent = "…";
    const r = await chrome.runtime.sendMessage({ cmd: b.dataset.cmd, variante: b.dataset.variante });
    resultat.textContent = JSON.stringify(r, null, 2);
  });
}

async function rafraichir() {
  const e = await chrome.runtime.sendMessage({ cmd: "etat" });
  etat.textContent = JSON.stringify(e, null, 2);
}
rafraichir();
setInterval(rafraichir, 1000);
