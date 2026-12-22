// Webcam « RiotDroid Camera » : source Media Foundation chargée par le service caméra de Windows
// (Frame Server). Elle ne filme rien : elle lit les images que l'assistant dépose dans le fichier d'échange.
//
// Verrous : la source peut appeler le flux en tenant son propre verrou, jamais l'inverse. Le fil du flux ne
// prend que le verrou du flux. Les jetons de l'appelant sont libérés hors de tout verrou.
#include "mf_manquant.h"

#include <cwchar>
#include <new>
#include <utility>

#include "image.h"
#include "partage.h"

static HMODULE g_module = nullptr;
static volatile LONG g_objets = 0;

constexpr LONGLONG kSeconde = 10000000;  // unité de temps de Media Foundation : 100 ns
constexpr UINT32 kImagesParSeconde = 30;
constexpr LONGLONG kPeriode = kSeconde / kImagesParSeconde;

// Types proposés, le premier par défaut. La zone est un carré de la hauteur de l'image.
struct Format {
    UINT32 l, h;
};
constexpr Format kFormats[] = {{1280, 720}, {640, 480}};
constexpr DWORD kNbFormats = sizeof kFormats / sizeof kFormats[0];

struct Verrou {
    CRITICAL_SECTION* cs;
    explicit Verrou(CRITICAL_SECTION* c) : cs(c) { EnterCriticalSection(cs); }
    ~Verrou() { LeaveCriticalSection(cs); }
    Verrou(const Verrou&) = delete;
    Verrou& operator=(const Verrou&) = delete;
};

template <class T>
static void liberer(T*& objet) {
    if (T* ancien = std::exchange(objet, nullptr)) ancien->Release();
}

#define COMPTEUR_DE_REFERENCES                                      \
    STDMETHODIMP_(ULONG) AddRef() override {                        \
        return static_cast<ULONG>(InterlockedIncrement(&m_refs));   \
    }                                                               \
    STDMETHODIMP_(ULONG) Release() override {                       \
        const LONG reste = InterlockedDecrement(&m_refs);           \
        if (reste == 0) delete this;                                \
        return static_cast<ULONG>(reste);                           \
    }

// Aucune propriété de caméra (zoom, exposition...).
#define PROPRIETES_ABSENTES                                                                                            \
    STDMETHODIMP KsProperty(void*, ULONG, void*, ULONG, ULONG*) override { return HRESULT_FROM_WIN32(ERROR_SET_NOT_FOUND); } \
    STDMETHODIMP KsMethod(void*, ULONG, void*, ULONG, ULONG*) override { return HRESULT_FROM_WIN32(ERROR_SET_NOT_FOUND); }   \
    STDMETHODIMP KsEvent(void*, ULONG, void*, ULONG, ULONG*) override { return HRESULT_FROM_WIN32(ERROR_SET_NOT_FOUND); }

// IMFMediaEventGenerator, transmis à m_file. GetEvent peut attendre : il est appelé sans le verrou.
#define GENERATEUR_D_EVENEMENTS                                                                       \
    STDMETHODIMP GetEvent(DWORD drapeaux, IMFMediaEvent** e) override {                               \
        IMFMediaEventQueue* file;                                                                     \
        {                                                                                             \
            Verrou v(&m_cs);                                                                          \
            if (m_ferme) return MF_E_SHUTDOWN;                                                        \
            file = m_file;                                                                            \
            file->AddRef();                                                                           \
        }                                                                                             \
        const HRESULT hr = file->GetEvent(drapeaux, e);                                               \
        file->Release();                                                                              \
        return hr;                                                                                    \
    }                                                                                                 \
    STDMETHODIMP BeginGetEvent(IMFAsyncCallback* rappel, IUnknown* etat) override {                   \
        Verrou v(&m_cs);                                                                              \
        return m_ferme ? MF_E_SHUTDOWN : m_file->BeginGetEvent(rappel, etat);                         \
    }                                                                                                 \
    STDMETHODIMP EndGetEvent(IMFAsyncResult* r, IMFMediaEvent** e) override {                         \
        Verrou v(&m_cs);                                                                              \
        return m_ferme ? MF_E_SHUTDOWN : m_file->EndGetEvent(r, e);                                   \
    }                                                                                                 \
    STDMETHODIMP QueueEvent(MediaEventType t, REFGUID g, HRESULT s, const PROPVARIANT* v) override {  \
        Verrou verrou(&m_cs);                                                                         \
        return m_ferme ? MF_E_SHUTDOWN : m_file->QueueEventParamVar(t, g, s, v);                      \
    }

static HRESULT evenement_date(IMFMediaEventQueue* file, MediaEventType type) {
    PROPVARIANT v;
    PropVariantInit(&v);
    v.vt = VT_I8;
    v.hVal.QuadPart = MFGetSystemTime();
    return file->QueueEventParamVar(type, GUID_NULL, S_OK, &v);
}

// Format correspondant au type actuel du flux, null si ce n'est pas l'un des nôtres.
static const Format* format_du_type(IMFMediaTypeHandler* gestionnaire) {
    IMFMediaType* type = nullptr;
    if (FAILED(gestionnaire->GetCurrentMediaType(&type))) return nullptr;
    GUID sous_type = GUID_NULL;
    UINT32 l = 0, h = 0;
    const bool lu = SUCCEEDED(type->GetGUID(MF_MT_SUBTYPE, &sous_type)) &&
                    SUCCEEDED(MFGetAttributeSize(type, MF_MT_FRAME_SIZE, &l, &h));
    type->Release();
    if (!lu || sous_type != MFVideoFormat_NV12) return nullptr;
    for (const Format& f : kFormats)
        if (f.l == l && f.h == h) return &f;
    return nullptr;
}

// ---------------------------------------------------------------- lecture du fichier d'échange

// Le fichier est dans un dossier où l'utilisateur peut écrire, et ce code tourne dans un service de Windows :
// un lien ou un fichier étranger mis à sa place est refusé, sans jamais y écrire.
class Lecteur {
  public:
    ~Lecteur() {
        fermer();
        delete[] m_bonne;
        delete[] m_brouillon;
    }

    bool preparer() {
        m_bonne = new (std::nothrow) uint8_t[kTailleImage];
        m_brouillon = new (std::nothrow) uint8_t[kTailleImage];
        return m_bonne && m_brouillon;
    }

    // Signale la demande et rend le carré NV12 à montrer, ou null pour une image noire.
    const uint8_t* image(int cote) {
        const uint64_t t = GetTickCount64();
        if (!ouvrir()) {
            m_cote = 0;
            return nullptr;
        }
        demander(m_base, cote, t);
        if (lire_image(m_base, kTailleFichier, cote, t, m_brouillon)) {
            std::swap(m_bonne, m_brouillon);
            m_cote = cote;
            m_date = t;
            return m_bonne;
        }
        // Lecture tombée pendant une écriture : la dernière bonne image évite un éclair noir. Si l'assistant
        // s'est arrêté (en-tête effacé ou image périmée), plus rien n'est montré.
        const uint64_t date = static_cast<const Entete*>(m_base)->image_ms.load(std::memory_order_relaxed);
        const bool garder = m_cote == cote && t - m_date < kGardeMs && entete_valide() && date_proche(date, t, 2001);
        if (!garder) m_cote = 0;
        fermer();
        return garder ? m_bonne : nullptr;
    }

    void fermer() {
        if (m_base) UnmapViewOfFile(m_base);
        m_base = nullptr;
    }

  private:
    static constexpr uint64_t kGardeMs = 200;
    static constexpr DWORD kCheminMax = 1024;

    bool entete_valide() const {
        const volatile Entete* e = static_cast<const volatile Entete*>(m_base);
        return e->magie == kMagie && e->version == kVersion;
    }

    // Chemin réel, sans lien ni nom court. Faux si `place` ne suffit pas.
    static bool chemin_reel(HANDLE h, wchar_t* sortie, DWORD place) {
        const DWORD n = GetFinalPathNameByHandleW(h, sortie, place, FILE_NAME_NORMALIZED | VOLUME_NAME_DOS);
        return n > 0 && n < place;
    }

    // Le vrai %ProgramData% suivi de notre chemin : seul emplacement accepté pour le fichier.
    bool trouver_chemin() {
        if (m_chemin[0]) return true;
        wchar_t dossier[kCheminMax];
        const DWORD n = GetEnvironmentVariableW(L"ProgramData", dossier, kCheminMax);
        if (n == 0 || n >= kCheminMax) return false;
        HANDLE h = CreateFileW(dossier, 0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr, OPEN_EXISTING,
                               FILE_FLAG_BACKUP_SEMANTICS, nullptr);
        if (h == INVALID_HANDLE_VALUE) return false;
        const bool lu = chemin_reel(h, dossier, kCheminMax);
        CloseHandle(h);
        if (!lu || wcslen(dossier) + wcslen(kFichierEchange) >= kCheminMax) return false;
        wcscpy(m_chemin, dossier);
        wcscat(m_chemin, kFichierEchange);
        return true;
    }

    bool fichier_attendu(HANDLE h) const {
        if (GetFileType(h) != FILE_TYPE_DISK) return false;
        BY_HANDLE_FILE_INFORMATION i;
        if (!GetFileInformationByHandle(h, &i)) return false;
        if (i.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY)) return false;
        if (i.nNumberOfLinks > 1) return false;
        if (((static_cast<uint64_t>(i.nFileSizeHigh) << 32) | i.nFileSizeLow) < kTailleFichier) return false;
        wchar_t reel[kCheminMax];
        return chemin_reel(h, reel, kCheminMax) && _wcsicmp(reel, m_chemin) == 0;
    }

    bool ouvrir() {
        if (m_base) return true;
        if (!trouver_chemin()) return false;
        HANDLE h = CreateFileW(m_chemin, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                               nullptr, OPEN_EXISTING,
                               FILE_FLAG_OPEN_REPARSE_POINT | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION, nullptr);
        if (h == INVALID_HANDLE_VALUE) return false;
        if (fichier_attendu(h)) {
            if (HANDLE projection = CreateFileMappingW(h, nullptr, PAGE_READWRITE, 0, kTailleFichier, nullptr)) {
                m_base = MapViewOfFile(projection, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, kTailleFichier);
                CloseHandle(projection);
            }
        }
        // La vue suffit ; ne pas garder le fichier ouvert aide Windows à le supprimer quand l'assistant s'arrête.
        CloseHandle(h);
        if (m_base && !entete_valide()) fermer();
        return m_base != nullptr;
    }

    void* m_base = nullptr;
    uint8_t* m_bonne = nullptr;      // dernière image lue en entier
    uint8_t* m_brouillon = nullptr;  // lecture en cours
    int m_cote = 0;                  // côté de m_bonne, 0 si elle ne doit plus servir
    uint64_t m_date = 0;
    wchar_t m_chemin[kCheminMax] = L"";
};

// ---------------------------------------------------------------- flux

// Jetons des images demandées, dans l'ordre. Un jeton peut être null. Le destructeur les libère : déclaré avant
// un Verrou, un objet Jetons est vidé après lui.
class Jetons {
  public:
    Jetons() = default;
    ~Jetons() {
        while (!vide())
            if (IUnknown* jeton = retirer()) jeton->Release();
    }
    Jetons(const Jetons&) = delete;
    Jetons& operator=(const Jetons&) = delete;

    bool vide() const { return m_nombre == 0; }
    bool ajouter(IUnknown* jeton) {
        if (m_nombre == kMax) return false;
        if (jeton) jeton->AddRef();
        m_jetons[(m_debut + m_nombre++) % kMax] = jeton;
        return true;
    }
    // La référence passe à l'appelant.
    IUnknown* retirer() {
        IUnknown* jeton = m_jetons[m_debut];
        m_debut = (m_debut + 1) % kMax;
        m_nombre--;
        return jeton;
    }
    void echanger(Jetons& autre) {
        std::swap(m_jetons, autre.m_jetons);
        std::swap(m_debut, autre.m_debut);
        std::swap(m_nombre, autre.m_nombre);
    }

  private:
    static constexpr unsigned kMax = 64;
    IUnknown* m_jetons[kMax] = {};
    unsigned m_debut = 0, m_nombre = 0;
};

class Flux final : public IMFMediaStream2, public IKsControl {
  public:
    explicit Flux(IMFMediaSource* source) : m_source(source) {
        InterlockedIncrement(&g_objets);
        InitializeCriticalSection(&m_cs);
        m_source->AddRef();
    }

    HRESULT preparer() {
        m_reveil = CreateEventW(nullptr, FALSE, FALSE, nullptr);
        if (!m_reveil) return HRESULT_FROM_WIN32(GetLastError());
        HRESULT hr = MFCreateEventQueue(&m_file);
        if (SUCCEEDED(hr)) hr = MFCreateAttributes(&m_attributs, 4);
        if (SUCCEEDED(hr)) hr = m_attributs->SetGUID(kFluxCategorie, kPinVideoCapture);
        if (SUCCEEDED(hr)) hr = m_attributs->SetUINT32(kFluxId, 0);
        if (SUCCEEDED(hr)) hr = m_attributs->SetUINT32(kFluxPartage, 1);
        if (SUCCEEDED(hr)) hr = m_attributs->SetUINT32(kFluxTypesSource, kSourceCouleur);

        IMFMediaType* types[kNbFormats] = {};
        for (DWORD i = 0; i < kNbFormats && SUCCEEDED(hr); i++) hr = creer_type(kFormats[i], &types[i]);
        if (SUCCEEDED(hr)) hr = MFCreateStreamDescriptor(0, kNbFormats, types, &m_descripteur);
        if (SUCCEEDED(hr)) hr = m_attributs->CopyAllItems(m_descripteur);
        if (SUCCEEDED(hr)) hr = m_descripteur->GetMediaTypeHandler(&m_type);
        if (SUCCEEDED(hr)) hr = m_type->SetCurrentMediaType(types[0]);
        for (IMFMediaType*& t : types) liberer(t);
        return hr;
    }

    // Valables pendant toute la vie du flux.
    IMFStreamDescriptor* descripteur() const { return m_descripteur; }
    IMFMediaTypeHandler* gestionnaire_de_type() const { return m_type; }
    IMFAttributes* attributs() const { return m_attributs; }

    HRESULT demarrer() {
        Verrou v(&m_cs);
        if (m_ferme) return MF_E_SHUTDOWN;
        const HRESULT hr = passer_en_marche();
        return FAILED(hr) ? hr : evenement_date(m_file, MEStreamStarted);
    }

    // Les jetons en attente passent dans `anciens` : l'appelant les libère après avoir rendu ses verrous.
    HRESULT arreter(Jetons& anciens, bool signaler) {
        Verrou v(&m_cs);
        if (m_ferme) return MF_E_SHUTDOWN;
        changer_etat(kFluxArrete);
        anciens.echanger(m_jetons);
        return signaler ? m_file->QueueEventParamVar(MEStreamStopped, GUID_NULL, S_OK, nullptr) : S_OK;
    }

    // Arrête le fil, puis rompt le cycle de références avec la source. Convient aussi après un échec de preparer().
    void fermer() {
        Jetons anciens;
        HANDLE fil;
        IMFMediaSource* source;
        {
            Verrou v(&m_cs);
            if (m_ferme) return;
            m_ferme = true;
            if (m_reveil) changer_etat(kFluxArrete);
            anciens.echanger(m_jetons);
            fil = std::exchange(m_fil, nullptr);
            source = std::exchange(m_source, nullptr);
            if (m_file) m_file->Shutdown();
        }
        if (fil) {
            // Le fil garde une référence sur le flux et sur la DLL : s'il est bloqué par un accès disque, il
            // finira seul plus tard, sans bloquer le service caméra.
            WaitForSingleObject(fil, 5000);
            CloseHandle(fil);
        }
        source->Release();
    }

    STDMETHODIMP QueryInterface(REFIID riid, void** ppv) override {
        if (!ppv) return E_POINTER;
        if (riid == IID_IUnknown || riid == IID_IMFMediaEventGenerator || riid == IID_IMFMediaStream || riid == kIidMediaStream2) {
            *ppv = static_cast<IMFMediaStream2*>(this);
        } else if (riid == kIidIKsControl) {
            *ppv = static_cast<IKsControl*>(this);
        } else {
            *ppv = nullptr;
            return E_NOINTERFACE;
        }
        AddRef();
        return S_OK;
    }
    COMPTEUR_DE_REFERENCES
    GENERATEUR_D_EVENEMENTS
    PROPRIETES_ABSENTES

    STDMETHODIMP GetMediaSource(IMFMediaSource** source) override {
        if (!source) return E_POINTER;
        Verrou v(&m_cs);
        if (m_ferme) return MF_E_SHUTDOWN;
        *source = m_source;
        m_source->AddRef();
        return S_OK;
    }
    STDMETHODIMP GetStreamDescriptor(IMFStreamDescriptor** d) override {
        if (!d) return E_POINTER;
        Verrou v(&m_cs);
        if (m_ferme) return MF_E_SHUTDOWN;
        *d = m_descripteur;
        m_descripteur->AddRef();
        return S_OK;
    }
    STDMETHODIMP RequestSample(IUnknown* jeton) override {
        Verrou v(&m_cs);
        if (m_ferme) return MF_E_SHUTDOWN;
        if (m_etat != kFluxEnMarche) return MF_E_MEDIA_SOURCE_WRONGSTATE;
        if (!m_jetons.ajouter(jeton)) return MF_E_NOTACCEPTING;
        SetEvent(m_reveil);
        return S_OK;
    }

    STDMETHODIMP SetStreamState(int etat) override {
        if (etat == kFluxArrete) {
            Jetons anciens;
            return arreter(anciens, false);
        }
        Verrou v(&m_cs);
        if (m_ferme) return MF_E_SHUTDOWN;
        if (etat == kFluxEnMarche) return passer_en_marche();
        if (etat != kFluxEnPause) return E_INVALIDARG;
        changer_etat(kFluxEnPause);
        return S_OK;
    }
    STDMETHODIMP GetStreamState(int* etat) override {
        if (!etat) return E_POINTER;
        Verrou v(&m_cs);
        if (m_ferme) return MF_E_SHUTDOWN;
        *etat = m_etat;
        return S_OK;
    }

  private:
    ~Flux() {
        if (m_file) m_file->Shutdown();
        liberer(m_file);
        liberer(m_type);
        liberer(m_descripteur);
        liberer(m_attributs);
        if (m_reveil) CloseHandle(m_reveil);
        DeleteCriticalSection(&m_cs);
        InterlockedDecrement(&g_objets);
    }

    static HRESULT creer_type(const Format& f, IMFMediaType** sortie) {
        IMFMediaType* t = nullptr;
        HRESULT hr = MFCreateMediaType(&t);
        if (FAILED(hr)) return hr;
        hr = t->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video);
        if (SUCCEEDED(hr)) hr = t->SetGUID(MF_MT_SUBTYPE, MFVideoFormat_NV12);
        if (SUCCEEDED(hr)) hr = MFSetAttributeSize(t, MF_MT_FRAME_SIZE, f.l, f.h);
        if (SUCCEEDED(hr)) hr = MFSetAttributeRatio(t, MF_MT_FRAME_RATE, kImagesParSeconde, 1);
        if (SUCCEEDED(hr)) hr = MFSetAttributeRatio(t, MF_MT_PIXEL_ASPECT_RATIO, 1, 1);
        if (SUCCEEDED(hr)) hr = t->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive);
        if (SUCCEEDED(hr)) hr = t->SetUINT32(MF_MT_ALL_SAMPLES_INDEPENDENT, TRUE);
        if (SUCCEEDED(hr)) hr = t->SetUINT32(MF_MT_FIXED_SIZE_SAMPLES, TRUE);
        if (SUCCEEDED(hr)) hr = t->SetUINT32(MF_MT_DEFAULT_STRIDE, f.l);
        if (SUCCEEDED(hr)) hr = t->SetUINT32(MF_MT_SAMPLE_SIZE, f.l * f.h * 3 / 2);
        if (FAILED(hr)) {
            t->Release();
            return hr;
        }
        *sortie = t;
        return S_OK;
    }

    // Les trois fonctions suivantes s'appellent avec le verrou.

    // Une image en préparation avant le changement ne sera pas livrée.
    void changer_etat(int etat) {
        m_etat = etat;
        m_generation++;
        SetEvent(m_reveil);
    }
    HRESULT passer_en_marche() {
        const HRESULT hr = lancer_fil();
        if (SUCCEEDED(hr)) changer_etat(kFluxEnMarche);
        return hr;
    }
    HRESULT lancer_fil() {
        if (m_fil) return S_OK;
        // Référence du fil sur la DLL, rendue par FreeLibraryAndExitThread : Windows ne la décharge pas sous lui.
        HMODULE module;
        if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, reinterpret_cast<LPCWSTR>(&g_module), &module))
            return HRESULT_FROM_WIN32(GetLastError());
        AddRef();
        m_fil = CreateThread(nullptr, 0, fil, this, 0, nullptr);
        if (m_fil) return S_OK;
        const HRESULT hr = HRESULT_FROM_WIN32(GetLastError());
        FreeLibrary(module);
        Release();  // jamais la dernière : l'appelant a la sienne
        return hr;
    }

    static DWORD WINAPI fil(void* parametre) {
        Flux* flux = static_cast<Flux*>(parametre);
        const HRESULT com = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
        flux->livrer();
        flux->Release();
        if (SUCCEEDED(com)) CoUninitialize();
        FreeLibraryAndExitThread(g_module, 0);
    }

    void livrer() {
        Lecteur lecteur;
        const bool lisible = lecteur.preparer();  // sinon, images noires
        // Sans la haute résolution, une attente de 33 ms peut en durer 47.
        HANDLE minuterie = CreateWaitableTimerExW(nullptr, nullptr, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
        LONGLONG prochaine = 0;
        unsigned echecs = 0;

        for (;;) {
            bool pret, en_marche;
            unsigned generation;
            {
                Verrou v(&m_cs);
                if (m_ferme) break;
                en_marche = m_etat == kFluxEnMarche;
                pret = en_marche && !m_jetons.vide();
                generation = m_generation;
            }
            if (!pret) {
                // Plus personne ne regarde : le fichier est rendu.
                if (!en_marche) lecteur.fermer();
                if (WaitForSingleObject(m_reveil, en_marche ? 500 : INFINITE) == WAIT_TIMEOUT) lecteur.fermer();
                continue;
            }
            const LONGLONG maintenant = MFGetSystemTime();
            if (prochaine > maintenant) {
                attendre(minuterie, prochaine - maintenant);
                continue;
            }
            // Cadence régulière, sans rattrapage après un retard.
            prochaine = maintenant - prochaine < kPeriode ? prochaine + kPeriode : maintenant + kPeriode;

            IMFSample* image = nullptr;
            const HRESULT hr = creer_image(lisible ? &lecteur : nullptr, &image);
            echecs = SUCCEEDED(hr) ? 0 : echecs + 1;
            if (FAILED(hr) && echecs < kImagesParSeconde) continue;  // nouvel essai à la prochaine échéance

            IUnknown* jeton = nullptr;
            {
                Verrou v(&m_cs);
                if (!m_ferme && generation == m_generation && !m_jetons.vide()) {
                    jeton = m_jetons.retirer();
                    if (image) {
                        if (jeton) image->SetUnknown(MFSampleExtension_Token, jeton);
                        m_file->QueueEventParamUnk(MEMediaSample, GUID_NULL, S_OK, image);
                    } else {
                        m_file->QueueEventParamVar(MEError, GUID_NULL, hr, nullptr);
                    }
                }
            }
            if (!image) echecs = 0;
            liberer(jeton);
            liberer(image);
        }
        if (minuterie) CloseHandle(minuterie);
    }

    // Attend `duree`, ou moins si l'état du flux change.
    void attendre(HANDLE minuterie, LONGLONG duree) {
        LARGE_INTEGER delai;
        delai.QuadPart = -duree;
        if (minuterie && SetWaitableTimer(minuterie, &delai, 0, nullptr, nullptr, FALSE)) {
            const HANDLE objets[] = {m_reveil, minuterie};
            WaitForMultipleObjects(2, objets, FALSE, 1000);
        } else {
            WaitForSingleObject(m_reveil, static_cast<DWORD>(duree / 10000 + 1));
        }
    }

    HRESULT creer_image(Lecteur* lecteur, IMFSample** sortie) {
        const Format* choisi = format_du_type(m_type);
        const Format f = choisi ? *choisi : kFormats[0];
        const int cote = static_cast<int>(f.h);
        const uint8_t* carre = lecteur ? lecteur->image(cote) : nullptr;

        // Tampon 2D, comme ceux d'une vraie caméra.
        IMFMediaBuffer* tampon = nullptr;
        IMF2DBuffer* tampon2d = nullptr;
        IMFSample* image = nullptr;
        HRESULT hr = MFCreate2DMediaBuffer(f.l, f.h, MFVideoFormat_NV12.Data1, FALSE, &tampon);
        if (SUCCEEDED(hr)) hr = tampon->QueryInterface(IID_IMF2DBuffer, reinterpret_cast<void**>(&tampon2d));
        if (SUCCEEDED(hr)) {
            BYTE* debut = nullptr;
            LONG pas = 0;
            hr = tampon2d->Lock2D(&debut, &pas);
            if (SUCCEEDED(hr)) {
                if (pas >= static_cast<LONG>(f.l)) composer(carre, cote, debut, pas, static_cast<int>(f.l), cote);
                else hr = E_UNEXPECTED;
                tampon2d->Unlock2D();
            }
        }
        DWORD octets = 0;
        if (SUCCEEDED(hr)) hr = tampon2d->GetContiguousLength(&octets);
        if (SUCCEEDED(hr)) hr = tampon->SetCurrentLength(octets);
        if (SUCCEEDED(hr)) hr = MFCreateSample(&image);
        if (SUCCEEDED(hr)) hr = image->AddBuffer(tampon);
        if (SUCCEEDED(hr)) hr = image->SetSampleTime(MFGetSystemTime());
        if (SUCCEEDED(hr)) hr = image->SetSampleDuration(kPeriode);
        liberer(tampon2d);
        liberer(tampon);
        if (FAILED(hr)) liberer(image);
        *sortie = image;
        return hr;
    }

    volatile LONG m_refs = 1;
    CRITICAL_SECTION m_cs;
    IMFMediaSource* m_source;  // référence rendue par fermer()
    IMFMediaEventQueue* m_file = nullptr;
    IMFAttributes* m_attributs = nullptr;
    IMFStreamDescriptor* m_descripteur = nullptr;
    IMFMediaTypeHandler* m_type = nullptr;
    HANDLE m_reveil = nullptr;
    HANDLE m_fil = nullptr;
    Jetons m_jetons;
    int m_etat = kFluxArrete;
    unsigned m_generation = 0;
    bool m_ferme = false;
};

// ---------------------------------------------------------------- source

class Source final : public IMFMediaSourceEx, public IMFGetService, public IKsControl {
  public:
    Source() {
        InterlockedIncrement(&g_objets);
        InitializeCriticalSection(&m_cs);
    }

    // Après un échec, appeler Shutdown avant de libérer la source.
    HRESULT preparer() {
        HRESULT hr = MFCreateEventQueue(&m_file);
        if (SUCCEEDED(hr)) hr = MFCreateAttributes(&m_attributs, 1);
        if (FAILED(hr)) return hr;
        m_flux = new (std::nothrow) Flux(this);
        if (!m_flux) return E_OUTOFMEMORY;
        hr = m_flux->preparer();
        if (FAILED(hr)) return hr;
        IMFStreamDescriptor* d = m_flux->descripteur();
        hr = MFCreatePresentationDescriptor(1, &d, &m_presentation);
        return FAILED(hr) ? hr : m_presentation->SelectStream(0);
    }

    STDMETHODIMP QueryInterface(REFIID riid, void** ppv) override {
        if (!ppv) return E_POINTER;
        if (riid == IID_IUnknown || riid == IID_IMFMediaEventGenerator || riid == IID_IMFMediaSource ||
            riid == IID_IMFMediaSourceEx) {
            *ppv = static_cast<IMFMediaSourceEx*>(this);
        } else if (riid == IID_IMFGetService) {
            *ppv = static_cast<IMFGetService*>(this);
        } else if (riid == kIidIKsControl) {
            *ppv = static_cast<IKsControl*>(this);
        } else {
            *ppv = nullptr;
            return E_NOINTERFACE;
        }
        AddRef();
        return S_OK;
    }
    COMPTEUR_DE_REFERENCES
    GENERATEUR_D_EVENEMENTS
    PROPRIETES_ABSENTES

    STDMETHODIMP GetCharacteristics(DWORD* c) override {
        if (!c) return E_POINTER;
        Verrou v(&m_cs);
        if (m_ferme) return MF_E_SHUTDOWN;
        *c = MFMEDIASOURCE_IS_LIVE;
        return S_OK;
    }
    STDMETHODIMP CreatePresentationDescriptor(IMFPresentationDescriptor** p) override {
        if (!p) return E_POINTER;
        Verrou v(&m_cs);
        return m_ferme ? MF_E_SHUTDOWN : m_presentation->Clone(p);
    }
    STDMETHODIMP Start(IMFPresentationDescriptor* p, const GUID*, const PROPVARIANT*) override {
        if (!p) return E_INVALIDARG;
        Jetons anciens;  // libérés après le verrou
        Verrou v(&m_cs);
        if (m_ferme) return MF_E_SHUTDOWN;
        BOOL choisi = FALSE;
        IMFStreamDescriptor* d = nullptr;
        HRESULT hr = p->GetStreamDescriptorByIndex(0, &choisi, &d);
        if (FAILED(hr)) return hr;
        if (choisi) hr = suivre_type(d);
        d->Release();
        if (FAILED(hr)) return hr;
        if (choisi) {
            hr = m_file->QueueEventParamUnk(m_deja_demarre ? MEUpdatedStream : MENewStream, GUID_NULL, S_OK,
                                            static_cast<IMFMediaStream2*>(m_flux));
            if (FAILED(hr)) return hr;
            m_deja_demarre = true;
        }
        hr = evenement_date(m_file, MESourceStarted);
        if (FAILED(hr)) return hr;
        return choisi ? m_flux->demarrer() : m_flux->arreter(anciens, false);
    }
    STDMETHODIMP Stop() override {
        Jetons anciens;  // libérés après le verrou
        Verrou v(&m_cs);
        if (m_ferme) return MF_E_SHUTDOWN;
        const HRESULT hr = m_flux->arreter(anciens, true);
        const HRESULT hr2 = m_file->QueueEventParamVar(MESourceStopped, GUID_NULL, S_OK, nullptr);
        return FAILED(hr) ? hr : hr2;
    }
    STDMETHODIMP Pause() override { return MF_E_INVALID_STATE_TRANSITION; }
    STDMETHODIMP Shutdown() override {
        {
            Verrou v(&m_cs);
            if (m_ferme) return MF_E_SHUTDOWN;
            m_ferme = true;
            if (m_file) m_file->Shutdown();
        }
        // m_flux ne change plus : pas besoin du verrou, qui bloquerait les autres appels pendant l'attente du fil.
        if (m_flux) m_flux->fermer();
        return S_OK;
    }

    STDMETHODIMP GetSourceAttributes(IMFAttributes** a) override {
        if (!a) return E_POINTER;
        Verrou v(&m_cs);
        if (m_ferme) return MF_E_SHUTDOWN;
        *a = m_attributs;
        m_attributs->AddRef();
        return S_OK;
    }
    STDMETHODIMP GetStreamAttributes(DWORD id, IMFAttributes** a) override {
        if (!a) return E_POINTER;
        Verrou v(&m_cs);
        if (m_ferme) return MF_E_SHUTDOWN;
        if (id != 0) return MF_E_INVALIDSTREAMNUMBER;
        *a = m_flux->attributs();
        (*a)->AddRef();
        return S_OK;
    }
    STDMETHODIMP SetD3DManager(IUnknown*) override { return S_OK; }

    STDMETHODIMP GetService(REFGUID, REFIID, LPVOID* ppv) override {
        if (ppv) *ppv = nullptr;
        return MF_E_UNSUPPORTED_SERVICE;
    }

  private:
    ~Source() {
        liberer(m_flux);
        liberer(m_presentation);
        if (m_file) m_file->Shutdown();
        liberer(m_file);
        liberer(m_attributs);
        DeleteCriticalSection(&m_cs);
        InterlockedDecrement(&g_objets);
    }

    // Adopte le type choisi par l'appelant dans le descripteur `d`, s'il fait partie des nôtres.
    HRESULT suivre_type(IMFStreamDescriptor* d) {
        IMFMediaTypeHandler* gestionnaire = nullptr;
        HRESULT hr = d->GetMediaTypeHandler(&gestionnaire);
        if (FAILED(hr)) return hr;
        IMFMediaType* type = nullptr;
        hr = format_du_type(gestionnaire) ? gestionnaire->GetCurrentMediaType(&type) : MF_E_INVALIDMEDIATYPE;
        if (SUCCEEDED(hr)) hr = m_flux->gestionnaire_de_type()->SetCurrentMediaType(type);
        liberer(type);
        gestionnaire->Release();
        return hr;
    }

    volatile LONG m_refs = 1;
    CRITICAL_SECTION m_cs;
    IMFMediaEventQueue* m_file = nullptr;
    IMFAttributes* m_attributs = nullptr;
    IMFPresentationDescriptor* m_presentation = nullptr;
    Flux* m_flux = nullptr;
    bool m_deja_demarre = false;
    bool m_ferme = false;
};

// ---------------------------------------------------------------- activateur

class Activateur final : public IMFActivate {
  public:
    Activateur() { InterlockedIncrement(&g_objets); }
    HRESULT preparer() { return MFCreateAttributes(&m_attributs, 4); }

    STDMETHODIMP QueryInterface(REFIID riid, void** ppv) override {
        if (!ppv) return E_POINTER;
        if (riid == IID_IUnknown || riid == IID_IMFAttributes || riid == IID_IMFActivate) {
            *ppv = static_cast<IMFActivate*>(this);
            AddRef();
            return S_OK;
        }
        *ppv = nullptr;
        return E_NOINTERFACE;
    }
    COMPTEUR_DE_REFERENCES

    STDMETHODIMP ActivateObject(REFIID riid, void** ppv) override {
        if (!ppv) return E_POINTER;
        *ppv = nullptr;
        Source* source = new (std::nothrow) Source();
        if (!source) return E_OUTOFMEMORY;
        HRESULT hr = source->preparer();
        if (SUCCEEDED(hr)) hr = source->QueryInterface(riid, ppv);
        if (FAILED(hr)) source->Shutdown();
        source->Release();
        return hr;
    }
    // C'est l'appelant qui ferme la source, par IMFMediaSource::Shutdown.
    STDMETHODIMP ShutdownObject() override { return S_OK; }
    STDMETHODIMP DetachObject() override { return S_OK; }

    // IMFAttributes, transmis à m_attributs.
    STDMETHODIMP GetItem(REFGUID k, PROPVARIANT* v) override { return m_attributs->GetItem(k, v); }
    STDMETHODIMP GetItemType(REFGUID k, MF_ATTRIBUTE_TYPE* t) override { return m_attributs->GetItemType(k, t); }
    STDMETHODIMP CompareItem(REFGUID k, REFPROPVARIANT v, WINBOOL* r) override { return m_attributs->CompareItem(k, v, r); }
    STDMETHODIMP Compare(IMFAttributes* a, MF_ATTRIBUTES_MATCH_TYPE m, WINBOOL* r) override { return m_attributs->Compare(a, m, r); }
    STDMETHODIMP GetUINT32(REFGUID k, UINT32* v) override { return m_attributs->GetUINT32(k, v); }
    STDMETHODIMP GetUINT64(REFGUID k, UINT64* v) override { return m_attributs->GetUINT64(k, v); }
    STDMETHODIMP GetDouble(REFGUID k, double* v) override { return m_attributs->GetDouble(k, v); }
    STDMETHODIMP GetGUID(REFGUID k, GUID* v) override { return m_attributs->GetGUID(k, v); }
    STDMETHODIMP GetStringLength(REFGUID k, UINT32* n) override { return m_attributs->GetStringLength(k, n); }
    STDMETHODIMP GetString(REFGUID k, LPWSTR s, UINT32 n, UINT32* l) override { return m_attributs->GetString(k, s, n, l); }
    STDMETHODIMP GetAllocatedString(REFGUID k, LPWSTR* s, UINT32* l) override { return m_attributs->GetAllocatedString(k, s, l); }
    STDMETHODIMP GetBlobSize(REFGUID k, UINT32* n) override { return m_attributs->GetBlobSize(k, n); }
    STDMETHODIMP GetBlob(REFGUID k, UINT8* b, UINT32 n, UINT32* l) override { return m_attributs->GetBlob(k, b, n, l); }
    STDMETHODIMP GetAllocatedBlob(REFGUID k, UINT8** b, UINT32* l) override { return m_attributs->GetAllocatedBlob(k, b, l); }
    STDMETHODIMP GetUnknown(REFGUID k, REFIID i, LPVOID* p) override { return m_attributs->GetUnknown(k, i, p); }
    STDMETHODIMP SetItem(REFGUID k, REFPROPVARIANT v) override { return m_attributs->SetItem(k, v); }
    STDMETHODIMP DeleteItem(REFGUID k) override { return m_attributs->DeleteItem(k); }
    STDMETHODIMP DeleteAllItems() override { return m_attributs->DeleteAllItems(); }
    STDMETHODIMP SetUINT32(REFGUID k, UINT32 v) override { return m_attributs->SetUINT32(k, v); }
    STDMETHODIMP SetUINT64(REFGUID k, UINT64 v) override { return m_attributs->SetUINT64(k, v); }
    STDMETHODIMP SetDouble(REFGUID k, double v) override { return m_attributs->SetDouble(k, v); }
    STDMETHODIMP SetGUID(REFGUID k, REFGUID v) override { return m_attributs->SetGUID(k, v); }
    STDMETHODIMP SetString(REFGUID k, LPCWSTR v) override { return m_attributs->SetString(k, v); }
    STDMETHODIMP SetBlob(REFGUID k, const UINT8* b, UINT32 n) override { return m_attributs->SetBlob(k, b, n); }
    STDMETHODIMP SetUnknown(REFGUID k, IUnknown* u) override { return m_attributs->SetUnknown(k, u); }
    STDMETHODIMP LockStore() override { return m_attributs->LockStore(); }
    STDMETHODIMP UnlockStore() override { return m_attributs->UnlockStore(); }
    STDMETHODIMP GetCount(UINT32* n) override { return m_attributs->GetCount(n); }
    STDMETHODIMP GetItemByIndex(UINT32 i, GUID* k, PROPVARIANT* v) override { return m_attributs->GetItemByIndex(i, k, v); }
    STDMETHODIMP CopyAllItems(IMFAttributes* a) override { return m_attributs->CopyAllItems(a); }

  private:
    ~Activateur() {
        liberer(m_attributs);
        InterlockedDecrement(&g_objets);
    }

    volatile LONG m_refs = 1;
    IMFAttributes* m_attributs = nullptr;
};

// ---------------------------------------------------------------- fabrique COM

// Objet unique, jamais détruit : ses références comptent dans g_objets, pour retenir la DLL.
class Fabrique final : public IClassFactory {
  public:
    STDMETHODIMP QueryInterface(REFIID riid, void** ppv) override {
        if (!ppv) return E_POINTER;
        if (riid == IID_IUnknown || riid == IID_IClassFactory) {
            *ppv = static_cast<IClassFactory*>(this);
            AddRef();
            return S_OK;
        }
        *ppv = nullptr;
        return E_NOINTERFACE;
    }
    STDMETHODIMP_(ULONG) AddRef() override {
        InterlockedIncrement(&g_objets);
        return 2;
    }
    STDMETHODIMP_(ULONG) Release() override {
        InterlockedDecrement(&g_objets);
        return 1;
    }
    STDMETHODIMP CreateInstance(IUnknown* englobant, REFIID riid, void** ppv) override {
        if (!ppv) return E_POINTER;
        *ppv = nullptr;
        if (englobant) return CLASS_E_NOAGGREGATION;
        Activateur* a = new (std::nothrow) Activateur();
        if (!a) return E_OUTOFMEMORY;
        HRESULT hr = a->preparer();
        if (SUCCEEDED(hr)) hr = a->QueryInterface(riid, ppv);
        a->Release();
        return hr;
    }
    STDMETHODIMP LockServer(BOOL verrouiller) override {
        if (verrouiller) InterlockedIncrement(&g_objets);
        else InterlockedDecrement(&g_objets);
        return S_OK;
    }
};
static Fabrique g_fabrique;

// ---------------------------------------------------------------- exports

extern "C" BOOL WINAPI DllMain(HINSTANCE module, DWORD raison, LPVOID) {
    if (raison == DLL_PROCESS_ATTACH) {
        g_module = module;
        DisableThreadLibraryCalls(module);
    }
    return TRUE;
}

extern "C" HRESULT STDAPICALLTYPE DllGetClassObject(REFCLSID clsid, REFIID riid, LPVOID* ppv) {
    if (!ppv) return E_POINTER;
    *ppv = nullptr;
    return clsid == kClsidCamera ? g_fabrique.QueryInterface(riid, ppv) : CLASS_E_CLASSNOTAVAILABLE;
}

extern "C" HRESULT STDAPICALLTYPE DllCanUnloadNow() { return g_objets == 0 ? S_OK : S_FALSE; }

constexpr wchar_t kCle[] = L"SOFTWARE\\Classes\\CLSID\\";

static LONG ecrire_texte(const wchar_t* cle, const wchar_t* nom, const wchar_t* valeur) {
    HKEY h;
    LONG r = RegCreateKeyExW(HKEY_LOCAL_MACHINE, cle, 0, nullptr, 0, KEY_SET_VALUE, nullptr, &h, nullptr);
    if (r != ERROR_SUCCESS) return r;
    r = RegSetValueExW(h, nom, 0, REG_SZ, reinterpret_cast<const BYTE*>(valeur),
                       static_cast<DWORD>((wcslen(valeur) + 1) * sizeof(wchar_t)));
    RegCloseKey(h);
    return r;
}

extern "C" HRESULT STDAPICALLTYPE DllUnregisterServer() {
    wchar_t cle[128];
    swprintf(cle, 128, L"%ls%ls", kCle, kClsidCameraTexte);
    const LONG r = RegDeleteTreeW(HKEY_LOCAL_MACHINE, cle);
    return r == ERROR_FILE_NOT_FOUND ? S_OK : HRESULT_FROM_WIN32(r);
}

extern "C" HRESULT STDAPICALLTYPE DllRegisterServer() {
    wchar_t chemin[MAX_PATH], cle[128], serveur[128];
    const DWORD n = GetModuleFileNameW(g_module, chemin, MAX_PATH);
    if (n == 0 || n >= MAX_PATH) return E_FAIL;
    swprintf(cle, 128, L"%ls%ls", kCle, kClsidCameraTexte);
    swprintf(serveur, 128, L"%ls\\InprocServer32", cle);
    LONG r = ecrire_texte(cle, nullptr, kNomCamera);
    if (r == ERROR_SUCCESS) r = ecrire_texte(serveur, nullptr, chemin);
    if (r == ERROR_SUCCESS) r = ecrire_texte(serveur, L"ThreadingModel", L"Both");
    if (r != ERROR_SUCCESS) DllUnregisterServer();
    return HRESULT_FROM_WIN32(r);
}
