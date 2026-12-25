"""Texte de la page d'une version : les nouveautés de NOUVEAUTES.md, puis comment
l'installer. Échoue si la version n'y a pas de partie, ou une partie vide.

python3 tools/nouveautes.py          vérifie la version de Cargo.toml
python3 tools/nouveautes.py 1.3.0    écrit le texte de cette version"""
import re
import sys
from pathlib import Path

RACINE = Path(__file__).resolve().parent.parent
INSTALLER = (
    "Télécharge RiotDroid-Installateur.exe et lance-le. "
    "Une copie déjà installée propose la mise à jour toute seule."
)


def nouveautes(texte, version):
    parties = re.split(r"^## +(.+?) *$", texte, flags=re.MULTILINE)
    trouvees = [t.strip() for nom, t in zip(parties[1::2], parties[2::2]) if nom == version]
    if len(trouvees) != 1 or not re.search(r"^- \S", trouvees[0], flags=re.MULTILINE):
        sys.exit(
            f"✘ NOUVEAUTES.md doit avoir une seule partie « ## {version} », "
            "avec au moins une nouveauté (« - … »)."
        )
    return trouvees[0]


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    cargo = (RACINE / "Cargo.toml").read_text(encoding="utf-8")
    version = sys.argv[1] if len(sys.argv) > 1 else re.search(
        r'^version = "(.+?)"', cargo, flags=re.MULTILINE
    ).group(1)
    texte = nouveautes((RACINE / "NOUVEAUTES.md").read_text(encoding="utf-8"), version)
    if len(sys.argv) > 1:
        print(f"{INSTALLER}\n\n## Nouveautés\n\n{texte}")
    else:
        print(f"✔ Nouveautés de la {version} présentes.")


if __name__ == "__main__":
    main()
