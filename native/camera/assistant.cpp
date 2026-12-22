// Assistant de la webcam, lancé par RiotDroid.
//   riotdroid-camera.exe --zone <200..1000> : crée la webcam, filme la zone autour de la souris et affiche le
//     cadre pendant qu'une application utilise la webcam ; s'arrête quand son entrée standard se ferme.
//     Écrit « PRET » ou « ERREUR <texte> » (UTF-8) sur sa sortie standard.
//   riotdroid-camera.exe --preparer-dossier : crée le dossier d'échange et ses droits (administrateur).
#include "mf_manquant.h"

#include <sddl.h>
#include <shlobj.h>

#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <string>
#include <vector>

#include "image.h"
#include "partage.h"
#include "zone.h"

constexpr DWORD kPeriodeMs = 33;
constexpr COLORREF kVert = RGB(0x00, 0xC8, 0x53);

static HANDLE g_arret = nullptr;  // signalé quand il faut s'arrêter

// ---------------------------------------------------------------- messages

// Écrit une ligne UTF-8, sans que la bibliothèque C n'y ajoute de \r.
static void ligne(const char* format, ...) {
    char texte[512];
    va_list arguments;
    va_start(arguments, format);
    int n = vsnprintf(texte, sizeof texte - 1, format, arguments);
    va_end(arguments);
    if (n < 0) return;
    n = std::min(n, static_cast<int>(sizeof texte) - 2);
    texte[n++] = '\n';
    DWORD ecrits;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), texte, static_cast<DWORD>(n), &ecrits, nullptr);
}

static unsigned long code(HRESULT hr) { return static_cast<unsigned long>(hr); }

// %ProgramData%, demandé à Windows : la variable d'environnement peut être changée par l'utilisateur.
static std::wstring program_data() {
    PWSTR chemin = nullptr;
    std::wstring resultat;
    if (SUCCEEDED(SHGetKnownFolderPath(FOLDERID_ProgramData, 0, nullptr, &chemin))) resultat = chemin;
    CoTaskMemFree(chemin);
    return resultat;
}

// ---------------------------------------------------------------- --preparer-dossier

// Seuls les administrateurs peuvent remplacer ou renommer le dossier d'échange.
constexpr wchar_t kDroitsParent[] = L"O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;LS)(A;OICI;0x1200a9;;;BU)";
constexpr wchar_t kDroitsEchange[] =
    L"O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1301bf;;;LS)(A;;0x1201bf;;;BU)(A;OICIIO;FA;;;CO)";

// Crée le dossier ou reprend celui qui existe, puis impose propriétaire et droits. Un lien est refusé.
static DWORD preparer_dossier(const std::wstring& chemin, const wchar_t* droits) {
    PSECURITY_DESCRIPTOR descripteur = nullptr;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(droits, SDDL_REVISION_1, &descripteur, nullptr))
        return GetLastError();
    SECURITY_ATTRIBUTES attributs = {sizeof attributs, descripteur, FALSE};
    DWORD erreur = ERROR_SUCCESS;
    if (!CreateDirectoryW(chemin.c_str(), &attributs)) erreur = GetLastError();
    if (erreur == ERROR_ALREADY_EXISTS) erreur = ERROR_SUCCESS;
    if (erreur == ERROR_SUCCESS) {
        HANDLE h = CreateFileW(chemin.c_str(), READ_CONTROL | WRITE_DAC | WRITE_OWNER | FILE_READ_ATTRIBUTES,
                               FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING,
                               FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, nullptr);
        BY_HANDLE_FILE_INFORMATION i;
        if (h == INVALID_HANDLE_VALUE) {
            erreur = GetLastError();
        } else {
            if (!GetFileInformationByHandle(h, &i)) erreur = GetLastError();
            else if (!(i.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) || (i.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT))
                erreur = ERROR_DIRECTORY;
            // Ne touche que ce dossier : SetNamedSecurityInfo suivrait aussi les liens placés dedans.
            else if (!SetKernelObjectSecurity(
                         h, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION, descripteur))
                erreur = GetLastError();
            CloseHandle(h);
        }
    }
    LocalFree(descripteur);
    return erreur;
}

static int preparer_dossiers() {
    if (!IsUserAnAdmin()) {
        ligne("ERREUR Les droits administrateur sont nécessaires.");
        return 1;
    }
    const std::wstring base = program_data();
    DWORD erreur = base.empty() ? static_cast<DWORD>(ERROR_PATH_NOT_FOUND) : preparer_dossier(base + kDossierParent, kDroitsParent);
    if (erreur == ERROR_SUCCESS) erreur = preparer_dossier(base + kDossierEchange, kDroitsEchange);
    if (erreur != ERROR_SUCCESS) {
        ligne("ERREUR Dossier d'échange de la caméra impossible à préparer (0x%08lX).", code(HRESULT_FROM_WIN32(erreur)));
        return 1;
    }
    // Un reste d'un autre utilisateur empêcherait l'assistant de créer le sien.
    DeleteFileW((base + kFichierEchange).c_str());
    return 0;
}

// ---------------------------------------------------------------- fichier d'échange

class Fichier {
  public:
    ~Fichier() { fermer(); }

    // Toujours un fichier neuf : un fichier déjà présent garderait ses propres droits, et l'écran y serait écrit.
    DWORD creer() {
        const std::wstring base = program_data();
        if (base.empty()) return ERROR_PATH_NOT_FOUND;
        const std::wstring chemin = base + kFichierEchange;
        PSECURITY_DESCRIPTOR descripteur = nullptr;
        // Propriétaire, administrateurs, système, service caméra (lecture et écriture).
        if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(
                L"D:P(A;;FA;;;OW)(A;;FA;;;BA)(A;;FA;;;SY)(A;;0x12019f;;;LS)", SDDL_REVISION_1, &descripteur, nullptr))
            return GetLastError();
        SECURITY_ATTRIBUTES attributs = {sizeof attributs, descripteur, FALSE};
        DWORD erreur = ERROR_SUCCESS;
        // Le fichier d'un assistant qui vient de s'arrêter disparaît quand le service caméra le rend.
        for (int essai = 0; essai < 30; essai++) {
            if (essai > 0 && WaitForSingleObject(g_arret, 100) == WAIT_OBJECT_0) break;
            DeleteFileW(chemin.c_str());
            // Sans FILE_SHARE_DELETE : un second assistant ne peut pas supprimer le fichier du premier.
            m_fichier = CreateFileW(chemin.c_str(), GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &attributs,
                                    CREATE_NEW,
                                    FILE_ATTRIBUTE_TEMPORARY | FILE_FLAG_DELETE_ON_CLOSE | FILE_FLAG_OPEN_REPARSE_POINT, nullptr);
            erreur = m_fichier == INVALID_HANDLE_VALUE ? GetLastError() : static_cast<DWORD>(ERROR_SUCCESS);
            if (erreur == ERROR_SUCCESS || erreur == ERROR_PATH_NOT_FOUND) break;
        }
        LocalFree(descripteur);
        if (erreur != ERROR_SUCCESS) return erreur;

        HANDLE projection = CreateFileMappingW(m_fichier, nullptr, PAGE_READWRITE, 0, kTailleFichier, nullptr);
        if (!projection) return GetLastError();
        m_base = MapViewOfFile(projection, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, kTailleFichier);
        if (!m_base) erreur = GetLastError();
        CloseHandle(projection);
        if (m_base) initialiser(m_base);
        return erreur;
    }

    // Efface l'image, puis supprime le fichier (FILE_FLAG_DELETE_ON_CLOSE).
    void fermer() {
        if (m_base) {
            const bool lu = demande_active(m_base, GetTickCount64());
            SecureZeroMemory(m_base, kTailleFichier);
            // La webcam voit l'en-tête effacé à l'image suivante et rend le fichier : Windows peut alors le supprimer.
            if (lu) Sleep(100);
            UnmapViewOfFile(m_base);
            m_base = nullptr;
        }
        if (m_fichier != INVALID_HANDLE_VALUE) CloseHandle(m_fichier);
        m_fichier = INVALID_HANDLE_VALUE;
    }

    void* base() const { return m_base; }

  private:
    HANDLE m_fichier = INVALID_HANDLE_VALUE;
    void* m_base = nullptr;
};

// ---------------------------------------------------------------- webcam

class Webcam {
  public:
    ~Webcam() { retirer(); }

    // Faux après avoir écrit la ligne ERREUR.
    bool creer() {
        HMODULE module = LoadLibraryExW(L"mfsensorgroup.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
        const auto fonction = module ? reinterpret_cast<CreerCameraVirtuelle>(
                                           reinterpret_cast<void*>(GetProcAddress(module, "MFCreateVirtualCamera")))
                                     : nullptr;
        if (!fonction) {
            ligne("ERREUR Windows 11 est nécessaire pour la caméra.");
            return false;
        }
        // Webcam logicielle, limitée à cette session et à cet utilisateur.
        HRESULT hr = fonction(0, 0, 0, kNomCamera, kClsidCameraTexte, nullptr, 0, &m_camera);
        if (SUCCEEDED(hr)) hr = m_camera->Start(nullptr);
        if (FAILED(hr)) {
            retirer();
            ligne("ERREUR Webcam impossible à créer (0x%08lX).", code(hr));
            return false;
        }
        return true;
    }

    void retirer() {
        if (!m_camera) return;
        m_camera->Remove();
        m_camera->Shutdown();
        m_camera->Release();
        m_camera = nullptr;
    }

  private:
    IMFVirtualCamera* m_camera = nullptr;
};

// ---------------------------------------------------------------- cadre

static LRESULT CALLBACK messages_du_cadre(HWND f, UINT message, WPARAM w, LPARAM l) {
    switch (message) {
        case WM_CLOSE:
            SetEvent(g_arret);
            return 0;
        case WM_DPICHANGED:
            return 0;  // tout est déjà en pixels réels
        case WM_NCHITTEST:
            return HTTRANSPARENT;
    }
    return DefWindowProcW(f, message, w, l);
}

class Cadre {
  public:
    ~Cadre() { detruire(); }

    DWORD creer() {
        WNDCLASSW classe = {};
        classe.lpfnWndProc = messages_du_cadre;
        classe.hInstance = GetModuleHandleW(nullptr);
        classe.hbrBackground = CreateSolidBrush(kVert);
        classe.lpszClassName = L"RiotDroidCadre";
        if (!RegisterClassW(&classe)) return GetLastError();
        m_fenetre = CreateWindowExW(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                                    classe.lpszClassName, L"", WS_POPUP, 0, 0, 0, 0, nullptr, nullptr, classe.hInstance, nullptr);
        if (!m_fenetre || !SetLayeredWindowAttributes(m_fenetre, 0, 255, LWA_ALPHA)) return GetLastError();
        // Sans quoi l'ancienne position du cadre peut apparaître dans l'image quand la souris bouge vite.
        SetWindowDisplayAffinity(m_fenetre, WDA_EXCLUDEFROMCAPTURE);
        return ERROR_SUCCESS;
    }

    bool montrer(Rect zone) {
        const Rect r = cadre_de(zone);
        if (r.l != m_l || r.h != m_h) {
            HRGN anneau = CreateRectRgn(0, 0, r.l, r.h);
            HRGN trou = CreateRectRgn(kBord, kBord, r.l - kBord, r.h - kBord);
            const bool decoupe = anneau && trou && CombineRgn(anneau, anneau, trou, RGN_DIFF) != ERROR &&
                                 SetWindowRgn(m_fenetre, anneau, TRUE);
            if (trou) DeleteObject(trou);
            if (!decoupe) {
                if (anneau) DeleteObject(anneau);  // sinon, la région appartient à Windows
                return false;
            }
            m_l = r.l;
            m_h = r.h;
        }
        m_visible = SetWindowPos(m_fenetre, HWND_TOPMOST, r.x, r.y, r.l, r.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        return m_visible;
    }

    void cacher() {
        if (m_visible) ShowWindow(m_fenetre, SW_HIDE);
        m_visible = false;
    }

    void detruire() {
        if (m_fenetre) DestroyWindow(m_fenetre);
        m_fenetre = nullptr;
        m_visible = false;
    }

  private:
    HWND m_fenetre = nullptr;
    int m_l = 0, m_h = 0;
    bool m_visible = false;
};

// ---------------------------------------------------------------- capture

// Copie d'une zone de l'écran en BGRA, première ligne en haut.
class Capture {
  public:
    ~Capture() { liberer(); }

    const uint8_t* prendre(Rect zone) {
        HDC ecran = GetDC(nullptr);
        if (!ecran) return nullptr;
        const bool copie = dimensionner(ecran, zone.l, zone.h) &&
                           BitBlt(m_dc, 0, 0, zone.l, zone.h, ecran, zone.x, zone.y, SRCCOPY);
        ReleaseDC(nullptr, ecran);
        GdiFlush();
        return copie ? static_cast<const uint8_t*>(m_pixels) : nullptr;
    }

  private:
    bool dimensionner(HDC ecran, int l, int h) {
        if (m_image && l == m_l && h == m_h) return true;
        liberer();
        BITMAPINFO info = {};
        info.bmiHeader.biSize = sizeof info.bmiHeader;
        info.bmiHeader.biWidth = l;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        m_dc = CreateCompatibleDC(ecran);
        m_image = m_dc ? CreateDIBSection(m_dc, &info, DIB_RGB_COLORS, &m_pixels, nullptr, 0) : nullptr;
        if (!m_image) {
            liberer();
            return false;
        }
        m_ancienne = SelectObject(m_dc, m_image);
        m_l = l;
        m_h = h;
        return true;
    }

    void liberer() {
        if (m_image) {
            SelectObject(m_dc, m_ancienne);
            DeleteObject(m_image);
        }
        if (m_dc) DeleteDC(m_dc);
        m_dc = nullptr;
        m_image = nullptr;
        m_pixels = nullptr;
    }

    HDC m_dc = nullptr;
    HBITMAP m_image = nullptr;
    HGDIOBJ m_ancienne = nullptr;
    void* m_pixels = nullptr;
    int m_l = 0, m_h = 0;
};

// ---------------------------------------------------------------- boucle principale

// Une image, si une application utilise la webcam. Le cadre est affiché avant toute capture : pas de cadre,
// pas de capture.
static void filmer(void* base, int cote_zone, Cadre& cadre, Capture& capture, std::vector<uint8_t>& nv12) {
    POINT souris;
    MONITORINFO ecran = {};
    ecran.cbSize = sizeof ecran;
    // GetCursorPos échoue quand la session est verrouillée.
    if (!demande_active(base, GetTickCount64()) || !GetCursorPos(&souris) ||
        !GetMonitorInfoW(MonitorFromPoint(souris, MONITOR_DEFAULTTONEAREST), &ecran)) {
        cadre.cacher();
        return;
    }
    const RECT& e = ecran.rcMonitor;
    const Rect zone = zone_pour(souris.x, souris.y, {static_cast<int>(e.left), static_cast<int>(e.top),
                                                     static_cast<int>(e.right - e.left), static_cast<int>(e.bottom - e.top)},
                                cote_zone);
    if (zone.l <= 0 || !cadre.montrer(zone)) {
        cadre.cacher();
        return;
    }
    const uint8_t* pixels = capture.prendre(zone);
    if (!pixels) return;
    // Le fichier peut contenir n'importe quoi : seules ces deux tailles existent.
    const int cote = static_cast<Entete*>(base)->cote_demande.load() == 480 ? 480 : 720;
    bgra_vers_nv12(pixels, zone.l * 4, zone.l, nv12.data(), cote);
    ecrire_image(base, nv12.data(), cote, GetTickCount64());
}

static void boucle(void* base, int cote_zone, Cadre& cadre) {
    Capture capture;
    std::vector<uint8_t> nv12(kTailleImage);
    HANDLE minuterie = CreateWaitableTimerExW(nullptr, nullptr, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
    if (!minuterie) minuterie = CreateWaitableTimerW(nullptr, FALSE, nullptr);
    LARGE_INTEGER debut;
    debut.QuadPart = -1;
    const bool minutee = minuterie && SetWaitableTimer(minuterie, &debut, kPeriodeMs, nullptr, nullptr, FALSE);
    const HANDLE objets[] = {g_arret, minuterie};
    const DWORD nombre = minutee ? 2 : 1;
    for (;;) {
        const DWORD r = MsgWaitForMultipleObjects(nombre, objets, FALSE, minutee ? INFINITE : kPeriodeMs, QS_ALLINPUT);
        if (r == WAIT_OBJECT_0 || r == WAIT_FAILED) break;
        MSG m;
        while (PeekMessageW(&m, nullptr, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        if (r == WAIT_TIMEOUT || (minutee && r == WAIT_OBJECT_0 + 1)) filmer(base, cote_zone, cadre, capture, nv12);
    }
    if (minuterie) CloseHandle(minuterie);
}

// RiotDroid garde notre entrée standard ouverte ; elle se ferme aussi s'il est tué.
static DWORD WINAPI surveiller_entree(void*) {
    char ignore[256];
    DWORD lus;
    while (ReadFile(GetStdHandle(STD_INPUT_HANDLE), ignore, sizeof ignore, &lus, nullptr) && lus > 0) {
    }
    SetEvent(g_arret);
    return 0;
}

// Ctrl+C ou fermeture de la console : même arrêt propre.
static BOOL WINAPI signal_console(DWORD type) {
    SetEvent(g_arret);
    // Pour les autres signaux, Windows tue l'assistant dès le retour de cette fonction.
    if (type != CTRL_C_EVENT && type != CTRL_BREAK_EVENT) Sleep(4000);
    return TRUE;
}

static int servir(int cote_zone) {
    g_arret = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    HANDLE entree = g_arret ? CreateThread(nullptr, 0, surveiller_entree, nullptr, 0, nullptr) : nullptr;
    if (!entree) {
        ligne("ERREUR Démarrage de la caméra impossible (0x%08lX).", code(HRESULT_FROM_WIN32(GetLastError())));
        return 1;
    }
    CloseHandle(entree);
    SetConsoleCtrlHandler(signal_console, TRUE);

    HRESULT hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    if (FAILED(hr)) {
        ligne("ERREUR Webcam impossible à créer (0x%08lX).", code(hr));
        return 1;
    }
    hr = MFStartup(MF_VERSION, MFSTARTUP_FULL);
    if (FAILED(hr)) {
        ligne("ERREUR Webcam impossible à créer (0x%08lX).", code(hr));
        CoUninitialize();
        return 1;
    }
    int sortie = 1;
    {
        // Détruits dans l'ordre inverse : cadre, webcam, puis fichier.
        Fichier fichier;
        Webcam webcam;
        Cadre cadre;
        DWORD erreur = fichier.creer();
        if (erreur == ERROR_FILE_EXISTS || erreur == ERROR_SHARING_VIOLATION) {
            ligne("ERREUR La caméra est déjà utilisée par un autre RiotDroid.");
        } else if (erreur != ERROR_SUCCESS) {
            ligne("ERREUR Fichier d'échange de la caméra impossible à créer (0x%08lX). Relance « riotdroid camera installer ».",
                  code(HRESULT_FROM_WIN32(erreur)));
        } else if ((erreur = cadre.creer()) != ERROR_SUCCESS) {
            ligne("ERREUR Cadre de la caméra impossible à créer (0x%08lX).", code(HRESULT_FROM_WIN32(erreur)));
        } else if (webcam.creer()) {
            ligne("PRET");
            boucle(fichier.base(), cote_zone, cadre);
            sortie = 0;
        }
    }
    MFShutdown();
    CoUninitialize();
    return sortie;
}

int main(int argc, char** argv) {
    // Avant tout le reste : les positions et les captures sont en pixels réels sur chaque écran.
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    if (argc == 2 && strcmp(argv[1], "--preparer-dossier") == 0) return preparer_dossiers();
    if (argc == 3 && strcmp(argv[1], "--zone") == 0) {
        char* fin;
        const long cote = strtol(argv[2], &fin, 10);
        if (fin != argv[2] && *fin == '\0' && cote >= 200 && cote <= 1000) return servir(static_cast<int>(cote));
    }
    ligne("ERREUR Utilisation : riotdroid-camera.exe --zone <200..1000> ou --preparer-dossier.");
    return 1;
}
