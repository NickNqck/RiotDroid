; Installateur de RiotDroid (NSIS 3.09). Construit par construire.sh, qui donne
; VERSION (X.Y.Z), EXE (riotdroid.exe), FENETRE (riotdroidw.exe) et SORTIE (dossier
; de sortie).
;
; Il pose les fichiers et appelle riotdroid.exe, qui fait le reste. Rien n'est
; jamais écrit dans les dossiers de données (%LOCALAPPDATA%\RiotDroid et
; %APPDATA%\RiotDroid).

Unicode true
Target amd64-unicode
SetCompressor /SOLID lzma
RequestExecutionLevel user
; Un fichier impossible à écrire ne peut pas être « ignoré » (en /S, il le serait
; sans rien dire) : l'installation s'arrête.
AllowSkipFiles off

!include MUI2.nsh
!include LogicLib.nsh
!include WinVer.nsh
!include x64.nsh
!include FileFunc.nsh

!define RACINE "${__FILEDIR__}/.."
!define CLE "Software\Microsoft\Windows\CurrentVersion\Uninstall\RiotDroid"

Name "RiotDroid"
OutFile "${SORTIE}/RiotDroid-Installateur.exe"
InstallDir "$LOCALAPPDATA\Programs\RiotDroid"
BrandingText "RiotDroid ${VERSION}"

; 1 : raccourci sur le bureau (la case de la première page).
Var Bureau
Var CaseBureau
!define MENU "$SMPROGRAMS\RiotDroid"

; --- Pages ------------------------------------------------------------------

; Textes par défaut remplacés : ils vouvoient.
!define MUI_ICON "${RACINE}/assets/riotdroid.ico"
!define MUI_UNICON "${RACINE}/assets/riotdroid.ico"

!define MUI_WELCOMEPAGE_TITLE "Installation de RiotDroid ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "RiotDroid affiche Riot Mobile sur ton PC.$\r$\n$\r$\nIl s'installe pour toi seul, sans droits administrateur. Tes comptes sont gardés si tu l'avais déjà.$\r$\n$\r$\nClique sur Installer pour continuer."
!define MUI_PAGE_CUSTOMFUNCTION_SHOW MontrerAccueil
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE QuitterAccueil
!insertmacro MUI_PAGE_WELCOME

!define MUI_PAGE_HEADER_SUBTEXT "Copie de RiotDroid sur ton PC."
!define MUI_INSTFILESPAGE_FINISHHEADER_SUBTEXT "RiotDroid est installé."
!define MUI_INSTFILESPAGE_ABORTHEADER_SUBTEXT "RiotDroid n'a pas été installé."
!insertmacro MUI_PAGE_INSTFILES

!define MUI_FINISHPAGE_TITLE "RiotDroid est installé"
!define MUI_FINISHPAGE_TEXT "RiotDroid te proposera de préparer Android (environ 10 Go), puis de créer ton premier compte."
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "Ouvrir RiotDroid"
!define MUI_FINISHPAGE_RUN_FUNCTION OuvrirRiotDroid
!insertmacro MUI_PAGE_FINISH

!define MUI_UNCONFIRMPAGE_TEXT_TOP "RiotDroid va être retiré de ce dossier. Clique sur Désinstaller pour continuer."
!insertmacro MUI_UNPAGE_CONFIRM
; MUI ne le retire pas de lui-même après la page.
!undef MUI_INSTFILESPAGE_ABORTHEADER_SUBTEXT
!define MUI_PAGE_HEADER_SUBTEXT "Retrait de RiotDroid de ton PC."
!define MUI_INSTFILESPAGE_FINISHHEADER_SUBTEXT "RiotDroid est désinstallé."
!define MUI_INSTFILESPAGE_ABORTHEADER_SUBTEXT "RiotDroid n'a pas été désinstallé."
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "French"

; --- Informations de version (les mêmes que celles de riotdroid.exe) --------

VIProductVersion "${VERSION}.0"
VIFileVersion "${VERSION}.0"
VIAddVersionKey /LANG=${LANG_FRENCH} "CompanyName" "NickNqck"
VIAddVersionKey /LANG=${LANG_FRENCH} "FileDescription" "RiotDroid"
VIAddVersionKey /LANG=${LANG_FRENCH} "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_FRENCH} "LegalCopyright" "Copyright (c) 2026 NickNqck"
VIAddVersionKey /LANG=${LANG_FRENCH} "OriginalFilename" "RiotDroid-Installateur.exe"
VIAddVersionKey /LANG=${LANG_FRENCH} "ProductName" "RiotDroid"
VIAddVersionKey /LANG=${LANG_FRENCH} "ProductVersion" "${VERSION}"

; --- Commun -----------------------------------------------------------------

; Windows refuse d'ouvrir en écriture un programme en cours d'exécution :
; c'est ainsi qu'on sait que RiotDroid (ou sa fenêtre des comptes) est ouvert. En
; silencieux : code 2.
!macro ESSAYER_PROGRAMME programme
    ${If} ${FileExists} "$INSTDIR\${programme}"
        ClearErrors
        FileOpen $0 "$INSTDIR\${programme}" a
        ${If} ${Errors}
            Goto ouvert
        ${EndIf}
        FileClose $0
    ${EndIf}
!macroend
!macro VERIFIER_FERME prefixe
Function ${prefixe}VerifierFerme
    essai:
    !insertmacro ESSAYER_PROGRAMME "riotdroid.exe"
    !insertmacro ESSAYER_PROGRAMME "riotdroidw.exe"
    Return
    ouvert:
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "RiotDroid est ouvert. Ferme-le, puis clique sur Réessayer." /SD IDCANCEL IDRETRY essai
    SetErrorLevel 2
    Abort
FunctionEnd
!macroend
!insertmacro VERIFIER_FERME ""
!insertmacro VERIFIER_FERME "un."

; --- Installation -----------------------------------------------------------

Function .onInit
    ; Coché par défaut, et en silencieux.
    StrCpy $Bureau 1

    ; Toujours ce dossier, même avec /D= : ainsi jamais dans les données.
    StrCpy $INSTDIR "$LOCALAPPDATA\Programs\RiotDroid"

    ; Sous Wine en silencieux (essai-wine.sh), la version de Windows n'est pas
    ; exigée.
    System::Call 'kernel32::GetModuleHandle(t "ntdll.dll") p .r0'
    System::Call 'kernel32::GetProcAddress(p r0, m "wine_get_version") p .r1'
    ${If} $1 P<> 0
    ${AndIf} ${Silent}
        Return
    ${EndIf}

    ${IfNot} ${AtLeastBuild} 22000
    ${OrIfNot} ${IsNativeAMD64}
        MessageBox MB_OK|MB_ICONSTOP "RiotDroid demande Windows 11 64 bits (processeur x64)." /SD IDOK
        SetErrorLevel 2
        Abort
    ${EndIf}
FunctionEnd

Function MontrerAccueil
    GetDlgItem $0 $HWNDPARENT 1
    SendMessage $0 ${WM_SETTEXT} 0 "STR:Installer"

    ; Sous le texte de la page, sur le même fond.
    ${NSD_CreateCheckbox} 120u 178u 195u 10u "Créer un raccourci sur le bureau"
    Pop $CaseBureau
    SetCtlColors $CaseBureau "" "${MUI_BGCOLOR}"
    ${If} $Bureau == 1
        ${NSD_Check} $CaseBureau
    ${EndIf}
FunctionEnd

Function QuitterAccueil
    ${NSD_GetState} $CaseBureau $0
    ${If} $0 == ${BST_CHECKED}
        StrCpy $Bureau 1
    ${Else}
        StrCpy $Bureau 0
    ${EndIf}
FunctionEnd

Function CopieImpossible
    MessageBox MB_OK|MB_ICONSTOP "RiotDroid n'a pas pu être copié dans $INSTDIR. Vérifie qu'il reste de la place et que rien ne bloque ce dossier, puis relance l'installation." /SD IDOK
    SetErrorLevel 2
    Abort
FunctionEnd

Function OuvrirRiotDroid
    Exec '"$INSTDIR\riotdroidw.exe"'
FunctionEnd

Section
    Call VerifierFerme

    ClearErrors
    SetOutPath "$INSTDIR"
    ${If} ${Errors}
        Call CopieImpossible
    ${EndIf}
    File "/oname=riotdroidw.exe" "${FENETRE}"
    File "/oname=riotdroid.exe" "${EXE}"
    File "/oname=LICENSE.txt" "${RACINE}/LICENSE"
    File "/oname=LICENCES-TIERCES.txt" "${RACINE}/LICENCES-TIERCES.txt"
    WriteUninstaller "$INSTDIR\Desinstaller.exe"
    ; Rien n'est inscrit dans le registre si la copie a échoué.
    ${If} ${Errors}
        Call CopieImpossible
    ${EndIf}

    WriteRegStr HKCU "${CLE}" "DisplayName" "RiotDroid"
    WriteRegStr HKCU "${CLE}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${CLE}" "Publisher" "NickNqck"
    WriteRegStr HKCU "${CLE}" "DisplayIcon" "$INSTDIR\riotdroid.exe"
    WriteRegStr HKCU "${CLE}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${CLE}" "UninstallString" '"$INSTDIR\Desinstaller.exe"'
    WriteRegStr HKCU "${CLE}" "QuietUninstallString" '"$INSTDIR\Desinstaller.exe" /S'
    ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
    IntFmt $0 "0x%08X" $0
    WriteRegDWORD HKCU "${CLE}" "EstimatedSize" $0
    WriteRegDWORD HKCU "${CLE}" "NoModify" 1
    WriteRegDWORD HKCU "${CLE}" "NoRepair" 1

    ; Le menu Démarrer toujours : sans raccourci du bureau, c'est lui qui ouvre
    ; RiotDroid. $1 : un raccourci manque.
    StrCpy $1 0
    ClearErrors
    CreateDirectory "${MENU}"
    CreateShortcut "${MENU}\RiotDroid.lnk" "$INSTDIR\riotdroidw.exe"
    CreateShortcut "${MENU}\Désinstaller RiotDroid.lnk" "$INSTDIR\Desinstaller.exe"
    ${If} $Bureau == 1
        CreateShortcut "$DESKTOP\RiotDroid.lnk" "$INSTDIR\riotdroidw.exe"
    ${Else}
        Delete "$DESKTOP\RiotDroid.lnk"
    ${EndIf}
    ${If} ${Errors}
        StrCpy $1 1
    ${EndIf}

    ; Raccourcis des comptes et commande « riotdroid », sans fenêtre.
    nsExec::ExecToLog '"$INSTDIR\riotdroid.exe" installation apres'
    Pop $0
    ${If} $0 == "3"
        MessageBox MB_OK|MB_ICONEXCLAMATION "Une autre copie de RiotDroid existe (installée avec cargo). Pour éviter les mélanges, lance « cargo uninstall riotdroid »." /SD IDOK
    ${ElseIf} $0 != "0"
        StrCpy $1 1
    ${EndIf}
    ; Windows garde les anciennes icônes des raccourcis tant qu'on ne lui dit rien
    ; (SHCNE_ASSOCCHANGED).
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
    ${If} $1 == 1
        MessageBox MB_OK|MB_ICONEXCLAMATION "RiotDroid est installé, mais un raccourci ou la commande « riotdroid » n'a pas pu être mis en place." /SD IDOK
    ${EndIf}
SectionEnd

; --- Désinstallation --------------------------------------------------------

Section Uninstall
    Call un.VerifierFerme

    StrCpy $1 ""
    MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Effacer aussi Android et tous tes comptes Riot enregistrés dans RiotDroid ? C'est définitif." /SD IDNO IDNO retrait
    StrCpy $1 " --donnees"
    retrait:
    ; RiotDroid a pu être ouvert pendant que la question attendait.
    Call un.VerifierFerme
    nsExec::ExecToLog '"$INSTDIR\riotdroid.exe" installation retrait$1'
    Pop $0
    ${If} $0 != "0"
        ${If} $1 == ""
            MessageBox MB_OK|MB_ICONEXCLAMATION "RiotDroid va être désinstallé, mais tout n'a pas pu être retiré (raccourcis, commande « riotdroid » ou webcam)." /SD IDOK
        ${Else}
            ; config.toml peut être déjà effacé : sdk_dir est nommé ici.
            MessageBox MB_OK|MB_ICONEXCLAMATION "RiotDroid va être désinstallé, mais tout n'a pas pu être retiré (raccourcis, commande « riotdroid », webcam ou données).$\r$\n$\r$\nCe qui reste des données est dans %LOCALAPPDATA%\RiotDroid et %APPDATA%\RiotDroid.$\r$\n$\r$\nSi tu avais choisi un autre dossier Android (sdk_dir dans config.toml), il est gardé, avec les connexions de tes comptes Riot : supprime-le toi-même." /SD IDOK
        ${EndIf}
    ${EndIf}

    ; Seulement les fichiers de RiotDroid, puis le dossier s'il est vide.
    ; Si un programme ne peut pas être supprimé, le désinstalleur et la clé
    ; restent, pour pouvoir recommencer. riotdroid.exe en dernier : il fait le
    ; retrait.
    ClearErrors
    Delete "$INSTDIR\riotdroidw.exe"
    ${If} ${Errors}
        MessageBox MB_OK|MB_ICONEXCLAMATION "riotdroidw.exe n'a pas pu être supprimé. Ferme RiotDroid, puis relance la désinstallation." /SD IDOK
        SetErrorLevel 2
        Abort
    ${EndIf}
    Delete "$INSTDIR\riotdroid.exe"
    ${If} ${Errors}
        MessageBox MB_OK|MB_ICONEXCLAMATION "riotdroid.exe n'a pas pu être supprimé. Ferme RiotDroid, puis relance la désinstallation." /SD IDOK
        SetErrorLevel 2
        Abort
    ${EndIf}
    Delete "$DESKTOP\RiotDroid.lnk"
    Delete "${MENU}\RiotDroid.lnk"
    Delete "${MENU}\Désinstaller RiotDroid.lnk"
    RMDir "${MENU}"
    Delete "$INSTDIR\riotdroid.ancien.exe"
    Delete "$INSTDIR\riotdroid.nouveau.exe"
    Delete "$INSTDIR\riotdroid.nouveau.exe.part"
    Delete "$INSTDIR\riotdroidw.ancien.exe"
    Delete "$INSTDIR\riotdroidw.nouveau.exe"
    Delete "$INSTDIR\riotdroidw.nouveau.exe.part"
    Delete "$INSTDIR\LICENSE.txt"
    Delete "$INSTDIR\LICENCES-TIERCES.txt"
    Delete "$INSTDIR\Desinstaller.exe"
    SetOutPath "$TEMP"
    RMDir "$INSTDIR"
    DeleteRegKey HKCU "${CLE}"
SectionEnd
