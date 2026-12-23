# Raccourci du bureau au choix, désinstallation facile

## Demande de NickNqck (23/12/2026)

- L'installateur propose un raccourci sur le bureau, **coché par défaut**.
- Le raccourci est aussi sur son bureau à lui.
- Désinstaller RiotDroid doit être facile.

## Constat

- L'installateur crée déjà « RiotDroid » sur le bureau, sans demander. « Préparer Android » le recrée aussi : il reviendrait après avoir été refusé.
- RiotDroid n'est pas dans le menu Démarrer : sans raccourci du bureau, on ne saurait plus l'ouvrir.
- La désinstallation existe, mais seulement dans les Paramètres de Windows.
- Le bureau de NickNqck a déjà `RiotDroid.lnk`, qui ouvre `%LOCALAPPDATA%\Programs\RiotDroid\riotdroidw.exe` (vérifié le 23/12/2026). Rien à y poser ; réinstaller case cochée le garde.

## Décisions

**Installateur.** Première page, case « Créer un raccourci sur le bureau », cochée à chaque installation. Décochée : pas de « RiotDroid » sur le bureau, et celui d'une installation précédente est retiré. En silencieux (`/S`) : comme cochée.

**Menu Démarrer.** Toujours un dossier « RiotDroid » avec « RiotDroid » et « Désinstaller RiotDroid ».

**Préparer Android.** Ne crée plus le raccourci du bureau pour une copie installée. Une copie compilée soi-même le garde, faute d'installateur. `riotdroid shortcut` le crée toujours à la demande.

**Fenêtre des comptes.** « Réglages » gagne « Désinstaller RiotDroid… », pour une copie installée seulement. Le clic éteint l'Android préparé à l'avance, lance le désinstalleur et ferme la fenêtre. Le désinstalleur demande confirmation, puis pose sa question habituelle sur les comptes (« Non » par défaut). Refusé si un compte est ouvert (« Ferme d'abord Riot Mobile. ») ou pendant un travail. Permis si Android n'est pas prêt ou si la liste des comptes est illisible.

**Désinstallation.** Retire aussi les deux entrées du menu Démarrer et leur dossier.

**Inchangé.** Les raccourcis par compte (« RiotDroid - Test ») sont créés à l'ajout d'un compte, quelle que soit la case. Le désinstalleur ne ferme jamais RiotDroid de force.

## Approche

Les raccourcis « RiotDroid » du bureau et du menu Démarrer passent de PowerShell (`riotdroid installation apres`) à `CreateShortcut` de NSIS : l'installateur connaît la case, et Wine peut les essayer. Écarté : la case sur la dernière page, où fermer la fenêtre avec la croix ferait perdre le choix.
