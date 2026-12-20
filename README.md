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
