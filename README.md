# RiotDroid

RiotDroid affiche l'application Android **Riot Mobile** dans sa propre fenêtre sur Windows 11, sans BlueStacks. Ce n'est pas un émulateur : c'est un lanceur Rust qui pilote l'**émulateur Android officiel de Google** (SDK Android, accéléré par la Plateforme d'hyperviseur Windows) et affiche son écran, avec souris et clavier.

RiotDroid ne contourne aucune détection d'émulateur ni vérification d'intégrité (Play Integrity). Si Riot Mobile refuse un jour de tourner dans un émulateur, RiotDroid ne cherchera pas à l'en empêcher.

## Prérequis

- Windows 11 x86_64.
- **Virtualisation SVM** (AMD) ou VT-x (Intel) activée dans le BIOS.
- Fonctionnalité Windows **Plateforme d'hyperviseur Windows** activée (Fonctionnalités Windows, puis redémarrage).
- **Java 17 ou plus** (requis par les outils du SDK Android).
- Environ 15 Go d'espace disque libre.

Pour vérifier tout cela, avec la marche à suivre en cas de problème :

```
riotdroid doctor
```

Tant que le SDK n'est pas installé, la vérification de l'hyperviseur est provisoire (indice fourni par Windows). Une fois l'émulateur installé, `riotdroid doctor` et `riotdroid setup` demandent à l'émulateur lui-même (`emulator -accel-check`) si l'accélération WHPX est utilisable, et s'arrêtent avec la marche à suivre sinon.

## Compiler

```
cargo build --release
```

L'exécutable est `target\release\riotdroid.exe`.

## Installation du SDK

```
riotdroid setup
```

Cette commande télécharge les outils du SDK Android, installe `platform-tools`, `emulator` et l'image système Android 34 avec Play Store, puis crée l'appareil virtuel `riotdroid`. Les licences Google ne sont **jamais acceptées automatiquement** : tu les lis et tu réponds toi-même dans la console.

Tout est installé dans `%LOCALAPPDATA%\RiotDroid` (environ 10 Go). `riotdroid setup` est lancé automatiquement par la commande principale si le SDK ou l'appareil est absent.

## Utilisation

Double-clique sur `riotdroid.exe`, ou lance `riotdroid` (équivalent à `riotdroid run`). RiotDroid démarre l'émulateur sans fenêtre, attend la fin du démarrage d'Android (jusqu'à 180 s), ouvre Riot Mobile et affiche l'écran.

Au double-clic, la console reste ouverte à la fin (« Appuie sur Entrée pour fermer. ») pour que tu puisses lire un éventuel message d'erreur.

### Premier lancement

Riot Mobile n'est pas encore installée : RiotDroid ouvre sa page du Play Store. Dans la fenêtre, connecte-toi à ton compte Google, puis installe Riot Mobile. Aux lancements suivants, elle s'ouvre directement.

### Commandes

| Commande | Effet |
| --- | --- |
| `riotdroid` ou `riotdroid run` | Démarre tout et affiche Riot Mobile |
| `riotdroid doctor` | Diagnostic de la machine |
| `riotdroid setup` | Installe le SDK et crée l'appareil virtuel |
| `riotdroid shortcut` | Crée le raccourci RiotDroid sur le bureau |
| `riotdroid start` | Démarre seulement l'émulateur |
| `riotdroid stop` | Arrête l'émulateur |

### Contrôles dans la fenêtre

- Clic gauche : toucher.
- Clic maintenu et déplacement : glisser.
- Molette : défilement.
- Clavier : saisie de texte.
- Échap : retour Android.

### Fermeture

Fermer la fenêtre éteint l'émulateur, mais seulement si RiotDroid l'a démarré lui-même. Un émulateur `riotdroid` déjà lancé (par `riotdroid start`) est réutilisé et laissé en marche.

Ctrl+C dans la console, ou la fermeture de la console, arrête aussi l'appareil virtuel `riotdroid` (et lui seul, jamais l'émulateur d'un autre programme), même s'il avait été démarré avant RiotDroid.

## Raccourci du bureau

```
riotdroid shortcut
```

Crée le raccourci « RiotDroid » (avec son icône) sur ton bureau. `riotdroid setup` le crée aussi à la fin de l'installation. Si tu déplaces `riotdroid.exe`, relance `riotdroid shortcut`.

## Caméra = écran du PC

Pour scanner un QR code (connexion au client Riot sur PC, par exemple), Riot Mobile utilise comme caméra l'image de ton écran principal.

1. Installe [OBS Studio](https://obsproject.com) à son emplacement par défaut. Ouvre OBS une fois après l'installation, puis ferme-le.
2. C'est tout : il n'y a rien à régler dans OBS. Au lancement, RiotDroid démarre OBS sur l'écran principal avec sa caméra virtuelle, la donne à l'émulateur, et ferme OBS quand tu fermes RiotDroid.

Ton OBS peut rester ouvert (pendant un stream, par exemple) : RiotDroid lance une instance à part, avec sa propre collection de scènes « RiotDroid » et son propre profil « RiotDroid ». Il ne touche ni à tes scènes ni à ton profil, et ton OBS se rouvrira ensuite sur ta collection et ton profil habituels.

Si OBS est installé ailleurs, indique son chemin dans `config.toml` :

```toml
obs_path = 'D:\Logiciels\obs-studio\bin\64bit\obs64.exe'
```

Pour ne pas utiliser la caméra :

```toml
camera = false
```

Sans OBS, ou si la caméra ne démarre pas, RiotDroid s'ouvre quand même, sans caméra, avec un message qui dit quoi faire. Si un émulateur `riotdroid` tournait déjà sans caméra, RiotDroid referme aussitôt son OBS : la caméra sera active au prochain démarrage (`riotdroid stop` puis relance).

### Limites connues

- Une seule caméra virtuelle OBS peut tourner à la fois : si ton OBS a déjà démarré sa propre caméra virtuelle, Riot Mobile verra son image. Arrête-la pendant le scan.
- Quand RiotDroid ferme son instance OBS, OBS peut afficher « confirmer la fermeture » ; elle est alors arrêtée de force après 15 s.
- Ne lance pas ton OBS pendant que RiotDroid tourne : les deux partagent le fichier de configuration d'OBS, et la collection de RiotDroid peut s'ouvrir dans ton OBS. Ouvre ton OBS avant RiotDroid, ou après l'avoir fermé.
- Fermer la fenêtre de la console (et non Ctrl+C) ne referme pas l'instance OBS de RiotDroid ni ne remet ta collection OBS : fermer avec Ctrl+C ou en fermant la fenêtre RiotDroid.

## Configuration

Fichier facultatif : `%APPDATA%\RiotDroid\config.toml`. Toutes les valeurs ont une valeur par défaut. Si l'image de l'écran apparaît à l'envers, ajoute :

```toml
flip_frames = true
```

L'émulateur utilise la carte graphique (`gpu = "host"` par défaut). Si l'écran reste noir, clignote ou si l'émulateur plante au démarrage (pilote graphique incompatible), passe au rendu logiciel, plus lent mais plus sûr :

```toml
gpu = "swiftshader_indirect"
```

## Désinstallation

1. Ferme RiotDroid (`riotdroid stop` si un émulateur tourne encore).
2. Supprime le dossier `%LOCALAPPDATA%\RiotDroid` (SDK, image système et appareil virtuel).
3. Supprime si présent `%APPDATA%\RiotDroid` (configuration) et `riotdroid.exe`.
