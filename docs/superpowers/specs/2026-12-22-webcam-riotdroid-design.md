# Webcam RiotDroid : la zone autour de la souris comme caméra de Riot Mobile

État : validée par NickNqck le 22/12/2026. Remplace la partie caméra de la v2 (OBS).

## But

Quand Riot Mobile ouvre la caméra pour scanner un QR code de connexion, il voit la zone de l'écran autour de la souris. Un cadre affiché à l'écran montre exactement ce que la caméra voit.

Réussite : souris posée sur le QR code du client Riot, Riot Mobile le scanne, qu'OBS soit ouvert ou non.

## Décidé par NickNqck

- Webcam propre à RiotDroid, sans OBS (22/12/2026).
- Elle filme la zone autour de la souris, avec un cadre visible qui la délimite (22/12/2026).

## Ce que voit l'utilisateur

1. Une seule fois : `riotdroid camera installer`. Windows demande les droits administrateur. `riotdroid setup` le propose aussi à la fin (`o/N`).
2. Il lance RiotDroid comme d'habitude. Aucun cadre à l'écran.
3. Dans Riot Mobile, il ouvre le scan : un cadre vert carré apparaît autour de la souris et la suit.
4. Il pose la souris sur le QR code : Riot Mobile le voit au centre, agrandi.
5. Riot Mobile ferme la caméra : le cadre disparaît.

`riotdroid camera desinstaller` retire tout (droits administrateur).

## Règles

- **Zone :** carré de 400 × 400 pixels réels centré sur la souris, réglable avec `camera_zone` dans `config.toml` (200 à 1000). Près d'un bord, il est décalé pour rester entier sur l'écran où se trouve la souris. Tous les écrans fonctionnent, y compris avec une mise à l'échelle de 125 ou 150 %.
- **Cadre :** 3 pixels, dessiné juste à l'extérieur de la zone, donc jamais dans l'image. Toujours au premier plan, traversé par les clics, ne prend jamais le focus. Le pointeur de la souris n'est pas filmé, pour ne pas cacher le QR code.
- **Image :** NV12, 30 images/s au plus, en 1280 × 960 (taille demandée par Riot Mobile), 1280 × 720 ou 640 × 480. En portrait, l'émulateur ne garde que la partie **gauche** de l'image (`crop_x = 0` dans son code), pas le centre : la zone est donc placée au milieu de cette partie (360 × 360 à x = 180 en 1280 × 960), le reste est noir. Corrigé le 22/12/2026 : la première version centrait la zone dans l'image entière, et Riot Mobile n'en voyait qu'un morceau.
- **Vie privée :** l'écran n'est filmé que pendant qu'une application utilise la webcam. Le cadre est donc aussi le témoin : pas de cadre, pas de capture. La webcam n'existe que pendant que RiotDroid tourne. Toute application du PC peut l'ouvrir pendant ce temps, comme n'importe quelle webcam ; le cadre apparaît alors aussi.
- **Pas de blocage :** webcam non installée, Windows 10 ou échec → avertissement `⚠` qui dit quoi faire, et RiotDroid s'ouvre sans caméra.
- **Démarrage complet :** l'émulateur démarre toujours avec `-no-snapshot`, avec ou sans caméra : aucun instantané n'est chargé ni enregistré. Sinon, un instantané pris sans caméra resterait, et le démarrage suivant sans caméra remettrait l'ancien disque : les utilisateurs Android (comptes) et les connexions créés depuis seraient perdus. De plus, l'appareil photo a planté après chargement d'un instantané ; aucun plantage sans (cause probable, non prouvée). Coût : tous les démarrages sont plus lents.

## Construction

Deux pièces Windows en C++, compilées dans le cloud avec mingw-w64 comme le test réussi, et intégrées dans `riotdroid.exe`. L'utilisateur n'a aucun compilateur C++ à installer : `cargo install --path .` suffit toujours. Sources et script de compilation dans `native/camera/`, binaires dans le dépôt.

- **`RiotDroidCam.dll`** : la webcam, chargée par le service caméra de Windows. Reprend la source du test. Elle ne filme rien : elle lit la dernière image dans un fichier partagé en mémoire, et y signale quand une application utilise la webcam. Sans image récente (plus de 2 s), elle envoie du noir.
- **`riotdroid-camera.exe`** : lancé et arrêté par RiotDroid. Crée la webcam « RiotDroid Camera », attend le signal de la DLL, puis capture la zone et affiche le cadre. Il s'arrête quand son entrée standard se ferme : si RiotDroid est fermé ou tué, la webcam et le cadre disparaissent.
- **Côté Rust :** `src/camera.rs` lance l'assistant, attend sa ligne `PRET` (10 s au plus), retrouve la webcam, puis démarre l'émulateur. Tout ce code reste testable sous Linux.

**Installation :** les deux fichiers vont dans `%ProgramFiles%\RiotDroid\`, où seul un administrateur peut écrire. Le test utilisait `%ProgramData%`, modifiable par tous : c'est exclu ici, car un service de Windows charge cette DLL. Après une mise à jour de RiotDroid, si les fichiers installés diffèrent de ceux intégrés, il demande de relancer `riotdroid camera installer`.

**Échange d'images :** fichier dans `%ProgramData%\RiotDroid\camera\`, accessible seulement à l'utilisateur, aux administrateurs et au service caméra (Local Service). Vidé et supprimé à la fermeture.

**Recherche de la webcam :** `parse_webcam_list` lit le vrai format Windows, `Camera '<nom>' can be specified by label as 'webcamN' or by id as '…'`, et garde l'ancien pour les autres versions. La webcam est reconnue au début du nom (« RiotDroid Camera »), car Windows ajoute un suffixe traduit. Le numéro est relu à chaque lancement.

## Retiré

Tout le code OBS (`obs.rs`, `obs_files.rs`, leurs tests, le contrôle OBS de `doctor`, `obs_path`). Un ancien `config.toml` contenant `obs_path` reste accepté. `doctor` indique à la place si la webcam est installée. La collection et le profil « RiotDroid » déjà créés dans OBS restent : le README dit comment les supprimer.

## Hors périmètre

Vidéo ou micro pour d'autres usages, Windows 10, raccourci clavier pour figer ou agrandir la zone, choix de la couleur du cadre.

## Solutions envisagées

| Solution | Verdict |
|---|---|
| Assistant et DLL en C++, intégrés à RiotDroid | **Retenue** : compilés et vérifiés ici, déjà éprouvés par le test |
| Tout en Rust | Écartée : la bibliothèque Rust pour Windows n'est pas accessible dans le cloud, ce code ne serait compilé pour la première fois que sur le PC |
| La DLL filme l'écran elle-même | Impossible : le service caméra tourne hors de la session de l'utilisateur |

## À vérifier sous Windows

- Riot Mobile scanne un vrai QR code. Son lecteur n'a pas encore été essayé : si son aperçu coupe plus que l'appareil photo, réduire la part occupée par la zone.
- Cadre exact sur chaque écran et à chaque mise à l'échelle.
- Cadre et webcam disparus après une fermeture normale, Ctrl+C, et la fermeture de la console.
- Utilisation avec OBS et sa caméra virtuelle ouverts.
