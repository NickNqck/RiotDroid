# RiotDroid : conception

**Date :** 20/12/2026 · **Auteur :** NickNqck (décision) / Claude (rédaction)

## But
Utiliser l'application Android **Riot Mobile** (`com.riotgames.mobile.leagueconnect`) directement sur le PC Windows de NickNqck, dans une fenêtre d'application Rust, sans installer BlueStacks.

## Décision d'approche (20/12/2026)
On n'écrit **pas** un Android de zéro (ART, framework, Google Play Services, traduction ARM : plusieurs années de travail, aucune garantie). RiotDroid est un **lanceur Rust qui pilote un vrai Android x86_64 virtualisé** : l'émulateur Android officiel de Google (SDK Android), accéléré par Windows Hypervisor Platform (WHPX) sur le Ryzen 7 5700X.

L'émulation est « limitée » au sens où RiotDroid n'expose qu'une seule chose : Riot Mobile, dans sa propre fenêtre, avec souris et clavier. Pas d'écran d'accueil Android à gérer, pas de multi-applis.

## Machine cible
- Windows 11 Pro 26H2, AMD Ryzen 7 5700X (AMD-V/SVM), 32 Go de RAM, RTX 4060 Ti 8 Go, carte mère MSI B550 GAMING GEN3.
- État de la virtualisation inconnu : RiotDroid doit le vérifier et expliquer comment l'activer.
- Java 21 installé (nécessaire aux outils du SDK, qui demandent Java 17 ou plus).

## Ce que fait RiotDroid
1. **Diagnostic** (`riotdroid doctor`) : SVM activé dans le BIOS, fonctionnalité Windows « Plateforme d'hyperviseur Windows » activée, Java ≥ 17 trouvé, place disque libre ≥ 15 Go. Messages en français, avec la marche à suivre.
2. **Installation** (`riotdroid setup`) : télécharge les outils en ligne de commande du SDK Android dans `%LOCALAPPDATA%\RiotDroid\sdk`, fait accepter les licences Google **par l'utilisateur lui-même**, installe `platform-tools`, `emulator` et l'image `system-images;android-34;google_apis_playstore;x86_64` (Play Store + traduction ARM intégrée), crée l'appareil virtuel `riotdroid`.
3. **Lancement** (`riotdroid`, sans argument) : démarre l'émulateur sans sa propre fenêtre, attend la fin du démarrage d'Android, ouvre Riot Mobile (ou sa page Play Store si elle n'est pas installée : l'utilisateur se connecte à Google et l'installe une fois), et affiche l'écran dans une fenêtre RiotDroid.
4. **Fenêtre** : image de l'écran Android en direct, proportions conservées (bandes noires si besoin) ; clic gauche = toucher, glisser = glisser, molette = défilement, clavier = saisie de texte, Échap = retour Android. Fermer la fenêtre éteint l'émulateur proprement.
5. **Arrêt** (`riotdroid stop`).

## Hors périmètre
- Contourner une détection d'émulateur ou une vérification d'intégrité (Play Integrity) : si Riot Mobile un jour refuse l'émulateur, RiotDroid ne le contournera pas.
- Son, caméra, notifications Windows, plusieurs applications, autre OS que Windows.
