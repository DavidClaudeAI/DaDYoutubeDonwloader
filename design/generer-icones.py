"""Fabrique toutes les icônes de YTD à partir de l'icône de David.

Étape 1 (une fois, quand le SVG change) : rendre `icone ytd.svg` en PNG 1024 × 1024 à fond transparent, avec Chrome :
    chrome --headless=new --disable-gpu --hide-scrollbars --default-background-color=00000000 \
        --window-size=1024,1024 --screenshot="<dossier design>\\icone-ytd-1024.png" "file:///<dossier design>/icone%20ytd.svg"
Étape 2 : `python design/generer-icones.py` depuis la racine du dépôt (Pillow nécessaire).
"""

from pathlib import Path

from PIL import Image

RACINE = Path(__file__).resolve().parent.parent
SOURCE = RACINE / "design" / "icone-ytd-1024.png"


def reduire(image: Image.Image, cote: int) -> Image.Image:
    return image.resize((cote, cote), Image.Resampling.LANCZOS)


def main() -> None:
    image = Image.open(SOURCE).convert("RGBA")
    if image.size != (1024, 1024):
        raise SystemExit(f"{SOURCE.name} doit faire 1024 × 1024 (trouvé {image.size})")

    # Extension : barre d'outils de Brave (16, 32) et page des extensions (48, 128).
    for cote in (16, 32, 48, 128):
        reduire(image, cote).save(RACINE / "ytd" / "extension" / "icones" / f"icon{cote}.png", optimize=True)

    # Programme : fichier .ico du programme et de l'installeur (barre des tâches, icône près de l'horloge, menu
    # Démarrer, toutes les échelles d'affichage de Windows), et image du titre des fenêtres.
    ressources = RACINE / "ytd" / "app" / "ressources"
    tailles = [16, 20, 24, 32, 40, 48, 64, 256]
    # Chaque taille est réduite depuis le 1024 (Pillow prend l'image fournie de la bonne taille).
    reduites = [reduire(image, t) for t in tailles]
    reduites[-1].save(ressources / "ytd.ico", sizes=[(t, t) for t in tailles], append_images=reduites[:-1])
    reduire(image, 64).save(ressources / "icone-64.png", optimize=True)


if __name__ == "__main__":
    main()
