# RiotDroid : installateur et mises à jour — Design

Date : 22/12/2026.

## Demande

NickNqck : « Le logiciel est au point, crée un installateur en .exe pour installer facilement riotdroid ainsi qu'un système de mise à jour automatique qui ne casse pas les comptes. »

**Choix de NickNqck (22/12/2026) :**
- le dépôt `NickNqck/RiotDroid` devient **public** ; installateur et mises à jour y sont publiés (Releases) ;
- quand une nouvelle version existe, RiotDroid **demande d'abord** ;
- l'installateur **s'occupe de tout** : Java et Plateforme d'hyperviseur Windows compris.

## Approches

| Sujet | Choix | Écarté |
|---|---|---|
| Installateur | **NSIS** : se construit et s'essaie sous Linux (Wine) comme sur GitHub | Inno Setup, MSI : Windows seulement |
| Mise à jour | **RiotDroid remplace son propre `riotdroid.exe`** après avoir essayé le nouveau | Relancer l'installateur en silence : retour en arrière plus fragile |
| Droits | **Installation pour l'utilisateur**, sans administrateur | `Program Files` : une demande Windows à chaque mise à jour |

## Où sont les choses

| Quoi | Où | Touché par une mise à jour |
|---|---|---|
| Programme | `%LOCALAPPDATA%\Programs\RiotDroid` | oui, `riotdroid.exe` seulement |
| Android, données des comptes, Java | `%LOCALAPPDATA%\RiotDroid` | **jamais** |
| Liste des comptes, réglages | `%APPDATA%\RiotDroid` | **jamais** (copiés avant) |
| Webcam | `%ProgramFiles%\RiotDroid` | seulement avec l'accord de l'utilisateur |

## Installer

1. `RiotDroid-Installateur.exe` (français, Windows 11 64 bits) : pas de droits administrateur. Il pose `riotdroid.exe`, le raccourci du bureau, la commande `riotdroid` dans les terminaux et l'entrée « Applications installées ».
2. Dernière page, case cochée : « Préparer Android maintenant (environ 10 Go) ». Un terminal guide la suite :
   - **Java absent :** Java 21 (Temurin) est téléchargé dans le dossier de RiotDroid, sans toucher au Java du PC.
   - **Hyperviseur inactif :** RiotDroid propose de l'activer (droits administrateur), puis demande de redémarrer. Ouvrir RiotDroid ensuite reprend l'installation.
   - **Virtualisation coupée dans le BIOS :** RiotDroid explique, il ne peut pas le faire.
   - Licences Google : lues et acceptées par l'utilisateur, comme aujourd'hui.
   - Android, caméra (proposée), puis choix du fichier Riot Mobile dans une fenêtre Windows. RiotDroid ne fournit ni ne télécharge Riot Mobile.

Installer par-dessus une version existante garde tout, et remet les raccourcis des comptes sur le bon programme.

## Mettre à jour

1. Au lancement, RiotDroid regarde s'il existe une version plus récente (3 s au plus). Sans réseau, il démarre normalement, sans message.
2. `RiotDroid 1.1.0 est disponible (tu as la 1.0.0). L'installer maintenant ? (O/n)`
   - Oui : téléchargement, vérification, remplacement, puis ouverture du compte demandé dans le même terminal.
   - Non : cette version n'est plus proposée ; une ligne rappelle `riotdroid maj`.
3. `riotdroid maj` cherche et installe à tout moment. `maj = false` dans `config.toml` coupe la recherche au lancement.

**Seule la copie installée se met à jour** : pas celle de `cargo install`. Rien n'est proposé pendant qu'un RiotDroid est ouvert.

## Ne pas casser les comptes

- Une mise à jour ne remplace que `riotdroid.exe`. L'émulateur n'est pas démarré.
- `comptes.toml` et `config.toml` sont copiés avant dans `%APPDATA%\RiotDroid\sauvegardes\<ancienne version>`.
- **La nouvelle version est essayée avant de remplacer l'ancienne** : elle doit démarrer et lire exactement la même liste de comptes. Sinon elle est jetée et l'ancienne continue.
- Un fichier de comptes écrit par la 1.0.0 doit rester lisible par toutes les versions suivantes (vérifié par un test, à chaque publication).
- `setup` ne recrée plus jamais Android sans accord quand des données de comptes existent. Aujourd'hui, s'il manque un petit fichier de réglages, il le recrée sans prévenir.

## Désinstaller

Depuis Windows. Retire le programme, les raccourcis, la commande et la webcam. Question à part, « Non » par défaut : effacer aussi Android et tous les comptes. Sans cela, réinstaller retrouve tout.

## Confiance

- Téléchargements en HTTPS depuis GitHub, empreinte SHA-256 vérifiée. Qui contrôle le compte GitHub contrôle les mises à jour.
- **Pas de signature payante :** au premier téléchargement, Windows affiche « Windows a protégé votre ordinateur » (Informations complémentaires, Exécuter quand même). Le contrôle intelligent des applications, s'il est actif, peut bloquer RiotDroid.
- **Signature gratuite :** demande à SignPath Foundation après la 1.0.0 (projet open source déjà publié exigé, acceptation non garantie). RiotDroid est préparé pour elle : licence libre, version dans les programmes, tout est vérifiable depuis les sources.
- **Licence MIT**, choisie par NickNqck le 22/12/2026. Les licences des dépendances sont fournies avec le programme.
- RiotDroid n'est pas affilié à Riot Games ; le README le dit.
