# RiotDroid : raccourci du bureau et caméra = écran du PC

**Date :** 20/12/2026 · Complète `2026-12-20-riotdroid-design.md` (qui reste en vigueur).

## Buts
1. **Démarrer RiotDroid depuis le bureau Windows** : un raccourci « RiotDroid » sur le bureau, avec une icône propre à RiotDroid, ouvre RiotDroid (installation si besoin, puis Riot Mobile dans sa fenêtre). Riot Mobile s'affiche dans la fenêtre RiotDroid comme dans la v1 (NickNqck n'a pas encore testé la v1 sous Windows : rien à corriger d'avance).
2. **Caméra de Riot Mobile = écran du PC** : quand Riot Mobile ouvre la caméra (cas d'usage de NickNqck : scanner le QR code de connexion affiché sur l'écran du PC pour se connecter plus vite), l'image de la caméra est l'écran principal du PC, en direct.

## Décisions (NickNqck, 20/12/2026)
- Caméra : **OBS Virtual Camera**. L'émulateur Android ne sait utiliser comme caméra qu'une webcam Windows ; OBS Studio (gratuit, installé par l'utilisateur) fournit la webcam virtuelle « OBS Virtual Camera ». RiotDroid lance et règle sa propre instance d'OBS : pas de réglage manuel dans OBS.
- RiotDroid doit marcher même si l'OBS de l'utilisateur est déjà ouvert (NickNqck, 20/12/2026).

## Comportement
### Raccourci
- `riotdroid shortcut` crée (ou remplace) `RiotDroid.lnk` sur le bureau de l'utilisateur (dossier Bureau réel, même s'il est redirigé vers OneDrive). Cible : le `riotdroid.exe` en cours d'exécution, dossier de travail : le sien, icône : celle de l'exe.
- `riotdroid setup` crée aussi le raccourci à la fin d'une installation réussie.
- Le raccourci ouvre la console normalement (l'acceptation des licences au premier lancement s'y fait).
- L'exe Windows porte une icône RiotDroid originale (aucun logo Riot, Android ni OBS).

### Caméra
- Option `camera` dans `config.toml`, vraie par défaut. Fausse : rien ne change par rapport à la v1.
- **RiotDroid marche que l'OBS de l'utilisateur soit ouvert ou non** (demande de NickNqck, 20/12/2026). RiotDroid ne pilote jamais l'OBS de l'utilisateur : il lance **sa propre instance d'OBS** (`--multi`), avec sa propre collection de scènes « RiotDroid » et son propre profil « RiotDroid », sans toucher aux scènes, au profil ni au flux de l'utilisateur. Pas de WebSocket.
- Au lancement (`riotdroid`), avant de démarrer l'émulateur :
  1. trouver OBS (`C:\Program Files\obs-studio\bin\64bit\obs64.exe`, ou `obs_path` de la config) ;
  2. écrire (à chaque fois) la collection « RiotDroid » (une scène « RiotDroid Caméra » qui capture l'écran principal) et le profil « RiotDroid » (sortie 1280×720, 30 i/s) dans le dossier de configuration d'OBS ;
  3. noter la collection et le profil que l'OBS de l'utilisateur ouvrira la prochaine fois ;
  4. lancer cette instance réduite dans la zone de notification, sur la collection, le profil et la scène RiotDroid, caméra virtuelle démarrée ;
  5. trouver le nom de webcam de l'émulateur (`emulator -webcam-list`) qui correspond à « OBS Virtual Camera » et démarrer l'émulateur avec cette webcam comme caméras arrière et avant.
- À la fermeture : fermer proprement l'instance RiotDroid d'OBS (pas de fermeture forcée, sinon OBS croit à un plantage au prochain démarrage ; forcée seulement si elle ne s'est pas fermée en 15 s), puis remettre la collection et le profil notés à l'étape 3, pour que l'OBS de l'utilisateur ne s'ouvre pas sur ceux de RiotDroid.
- Limite connue : il n'existe qu'une webcam « OBS Virtual Camera ». Si l'OBS de l'utilisateur a déjà démarré sa propre caméra virtuelle, Riot Mobile voit l'image de cet OBS-là ; RiotDroid le signale dans le README.
- Pas d'OBS, ou OBS sans webcam virtuelle, ou échec de lancement : **RiotDroid continue sans caméra** avec un avertissement en français qui dit quoi faire. Jamais d'arrêt de RiotDroid à cause de la caméra.
- `riotdroid doctor` signale OBS absent par un avertissement (pas un échec).

## Hors périmètre
- Webcam virtuelle écrite par RiotDroid, choix d'un autre écran que le principal, capture d'une seule fenêtre, son.
- Lecture du QR code par RiotDroid lui-même : c'est Riot Mobile qui scanne.
