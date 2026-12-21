# RiotDroid : plusieurs comptes Riot, sans compte Google — Design

Date : 21/12/2026. Complète `2026-12-20-riotdroid-design.md` et `2026-12-20-raccourci-et-camera-design.md` (la caméra = écran du PC reste).

## Demande

- Utiliser RiotDroid **sans jamais se connecter à Google**.
- **Plusieurs comptes Riot** sur le même RiotDroid, autant que voulu, chacun avec **ses propres données**.
- Choix de NickNqck (21/12/2026) : RiotDroid devient un lanceur où l'on choisit son compte. **La base est commune** à tous les comptes (Android, Riot Mobile installé une seule fois) ; **les données sensibles sont séparées** (données de l'appli, jetons de connexion, clés).
- Choix du compte : **menu au démarrage** dans la console et **un raccourci du bureau par compte**.
- Riot Mobile arrive par un **fichier fourni par l'utilisateur** (.apk, .xapk ou .apkm) : `riotdroid install <fichier>`. RiotDroid ne télécharge jamais l'appli lui-même.

## Approche

### Sans Google

- Image système `system-images;android-34;google_apis;x86_64` à la place de `google_apis_playstore` : pas de Play Store, donc aucune demande de compte Google. Les services Google restent présents (notifications de Riot Mobile), sans compte. Cette image accepte `adb root`, nécessaire pour les comptes.
- Appareil virtuel : `PlayStore.enabled=no`.
- **Migration** : un appareil virtuel existant fait avec l'image Play Store doit être recréé (ses données sont effacées). `setup` le détecte, explique et demande `o/N` ; refus = rien n'est touché et RiotDroid s'arrête avec une explication. Accord = arrêt de l'émulateur, nouvelle image, appareil recréé, ancienne image désinstallée (~1,5 Go libérés).
- Riot Mobile absent : plus de page Play Store ; message « Riot Mobile n'est pas installé dans l'émulateur. Télécharge-le (.apk, .xapk ou .apkm) puis lance `riotdroid install <fichier>`. »

### Installer Riot Mobile depuis un fichier

- Le fichier est une archive zip. S'il contient `AndroidManifest.xml` à la racine, c'est un .apk simple. Sinon RiotDroid extrait tous les `.apk` qu'il contient (format .xapk d'APKPure, .apkm d'APKMirror, .apks), dans un dossier temporaire ; les autres fichiers (OBB) sont ignorés avec un avertissement.
- Installation pour **tous les utilisateurs Android** : `adb install-multiple -r --user all <apk…>`. Une nouvelle version remplace l'ancienne pour tous les comptes, sans toucher à leurs données.
- Après l'installation, `com.riotgames.mobile.leagueconnect` doit être présent, sinon erreur « Le fichier installé n'est pas Riot Mobile ».
- Archive illisible ou sans .apk : erreur qui conseille un .apk ou un .xapk (les .apkm chiffrés ne sont pas lisibles).
- L'émulateur est démarré sans fenêtre si besoin, puis arrêté s'il ne tournait pas avant.

### Comptes = utilisateurs Android

- Chaque compte Riot est un **utilisateur Android secondaire** (id ≥ 10) : Android sépare ses données d'appli, son stockage et son trousseau de clés. Riot Mobile n'est installé qu'une fois et partagé (`pm install-existing`). L'utilisateur 0 n'est jamais un compte.
- Au début de chaque session : `adb root`, puis `setprop fw.max_users 64` (Android relit cette valeur à chaque création ; elle se perd au redémarrage, d'où la répétition). « Autant que voulu » = 63 comptes ; au-delà, erreur claire.
- Création : `pm create-user <nom>`, puis l'assistant de première configuration marqué comme terminé, puis Riot Mobile rendu disponible pour ce compte.
- Ouverture d'un compte : `am switch-user <id>`, attente que son stockage soit déverrouillé (60 s au plus), arrêt des autres comptes encore en mémoire, puis lancement de Riot Mobile. Un seul compte à la fois.
- Suppression : confirmation en **tapant le nom du compte** (irréversible), puis `pm remove-user <id>`.

### Registre des comptes

- `%APPDATA%\RiotDroid\comptes.toml` : liste `[[compte]]` avec `nom` et `utilisateur` (id Android).
- Nom : 1 à 32 caractères, lettres (accents compris), chiffres, espace, `-`, `_`, sans espace au début ni à la fin ; unique sans tenir compte de la casse.
- Fichier illisible : erreur qui le nomme, rien n'est écrasé. Compte du registre absent d'Android : erreur qui explique comment le recréer.

### Lancement

- `riotdroid` : menu des comptes (numéros, `a` pour ajouter) ; sans compte, il demande le nom du premier.
- `riotdroid --compte <nom>` : ouvre ce compte directement ; c'est ce qu'utilisent les raccourcis.
- Raccourcis : `RiotDroid.lnk` (menu) et `RiotDroid - <nom>.lnk` par compte, créé à l'ajout et supprimé à la suppression du compte.
- Commandes : `riotdroid comptes`, `riotdroid compte ajouter <nom>`, `riotdroid compte supprimer <nom>`, `riotdroid install <fichier>`, `riotdroid shortcut [--compte <nom>]`.
- Titre de la fenêtre : « RiotDroid — <nom du compte> ».
- La caméra (instance OBS de RiotDroid) marche pour tous les comptes, sans changement.

## Hors sujet

- Deux comptes affichés en même temps.
- Télécharger Riot Mobile automatiquement, contourner une détection d'émulateur ou Play Integrity.
