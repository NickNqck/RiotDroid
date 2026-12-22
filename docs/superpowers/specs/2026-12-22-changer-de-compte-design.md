# RiotDroid : changer de compte dans la même fenêtre — Design

Date : 22/12/2026. Complète `2026-12-21-comptes-sans-google-design.md`.

## Demande

Constat de NickNqck : `Test` et `Test2` ouverts en même temps donnent deux fenêtres synchronisées, et la seconde n'a pas la caméra. Il n'y a qu'un Android, qui n'affiche qu'un compte à la fois.

**Choix de NickNqck :** lancer un compte pendant qu'un autre est ouvert fait passer la fenêtre déjà ouverte sur ce compte, avec le bon titre et la caméra.

## Approches

| Approche | Pour | Contre |
|---|---|---|
| **Changer de compte dans la fenêtre ouverte (choisie)** | Rapide, Android déjà démarré, caméra conservée | Un seul compte affiché à la fois |
| Refuser le second lancement | Très simple | Environ une minute à chaque changement |
| Un Android par compte | Deux comptes affichés | 4 Go de mémoire et plusieurs Go de disque chacun, comptes à reconnecter, caméra à partager |

## Ce que voit l'utilisateur

1. `Test` est ouvert. Il lance le raccourci `Test2`, ou `riotdroid` puis son choix au menu.
2. Le nouveau terminal affiche `RiotDroid est déjà ouvert : « Test2 » s'y ouvre.` et se ferme.
3. La fenêtre passe au premier plan avec le titre `RiotDroid — ouverture de « Test2 »…`, puis `RiotDroid — Test2` avec Riot Mobile.

- **Même compte :** la fenêtre passe au premier plan, rien d'autre.
- **Nouveau compte choisi au menu :** il est créé puis ouvert dans la fenêtre existante, avec son raccourci.
- **Premier RiotDroid encore en démarrage :** la demande attend l'ouverture de la fenêtre.
- **Plusieurs demandes en attente :** seule la dernière est suivie.
- **RiotDroid en train de se fermer :** le second attend la fin (`RiotDroid est en train de se fermer, un instant…`), puis démarre normalement.
- **Échec :** le titre dit pourquoi, le terminal aussi, et la fenêtre ne prétend plus afficher l'ancien compte. Relancer un compte réessaie.

## Règles

- **Pendant le changement, clics, clavier et collage sont ignorés :** un mot de passe collé ne doit jamais arriver dans l'autre compte.
- **Échange entre les deux RiotDroid :** connexion sur `127.0.0.1` seulement, port libre choisi par Windows, écrit avec un jeton aléatoire dans `%APPDATA%\RiotDroid\instance.toml`. Sans le bon jeton, la demande est ignorée : une page web ou un autre programme ne peut pas changer de compte.
- **Une demande ne contient qu'un nom de compte**, vérifié comme à la création. Le premier RiotDroid relit lui-même le registre.
- **Fichier périmé** (RiotDroid tué) : personne ne répond, démarrage normal.
- La caméra et l'émulateur ne redémarrent pas.
- Fermer la fenêtre pendant un changement attend la fin de celui-ci (90 s au plus) avant d'éteindre Android : un compte en création n'est pas laissé à moitié fait.
- Les autres commandes (`install`, `compte ajouter`, `start`, `stop`…) ne changent pas.
