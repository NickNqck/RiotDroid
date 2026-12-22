// Identité de la webcam, et déclarations de Media Foundation absentes des en-têtes de mingw-w64.
#pragma once
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <mfapi.h>
#include <mferror.h>
#include <mfidl.h>
#include <mfobjects.h>

// Identifiant COM et nom de la webcam.
inline constexpr GUID kClsidCamera = {0xb4e0c6d2, 0x7a15, 0x4c39, {0x8e, 0x5b, 0x61, 0xf2, 0xa9, 0xd3, 0xc7, 0x84}};
inline constexpr wchar_t kClsidCameraTexte[] = L"{B4E0C6D2-7A15-4C39-8E5B-61F2A9D3C784}";
inline constexpr wchar_t kNomCamera[] = L"RiotDroid Camera";

// Dossier du fichier d'échange, sous %ProgramData% ; les deux côtés doivent employer le même.
inline constexpr wchar_t kDossierParent[] = L"\\RiotDroid";
inline constexpr wchar_t kDossierEchange[] = L"\\RiotDroid\\camera";
inline constexpr wchar_t kFichierEchange[] = L"\\RiotDroid\\camera\\image.bin";

inline constexpr GUID kIidIKsControl = {0x28f54685, 0x06fd, 0x11d2, {0xb2, 0x7a, 0x00, 0xa0, 0xc9, 0x22, 0x31, 0x96}};
inline constexpr GUID kIidMediaStream2 = {0xc5bc37d6, 0x75c7, 0x46a1, {0xa1, 0x32, 0x81, 0xb5, 0xf7, 0x23, 0xc2, 0x0f}};

inline constexpr GUID kPinVideoCapture = {0xfb6c4281, 0x0353, 0x11d1, {0x90, 0x5f, 0x00, 0x00, 0xc0, 0xcc, 0x16, 0xba}};
inline constexpr GUID kFluxCategorie = {0x2939e7b8, 0xa62e, 0x4579, {0xb6, 0x74, 0xd4, 0x07, 0x3d, 0xfa, 0xbb, 0xba}};
inline constexpr GUID kFluxId = {0x11bd5120, 0xd124, 0x446b, {0x88, 0xe6, 0x17, 0x06, 0x02, 0x57, 0xff, 0xf9}};
inline constexpr GUID kFluxPartage = {0x1cb378e9, 0xb279, 0x41d4, {0xaf, 0x97, 0x34, 0xa2, 0x43, 0xe6, 0x83, 0x20}};
inline constexpr GUID kFluxTypesSource = {0x17145fd1, 0x1b2b, 0x423c, {0x80, 0x01, 0x2b, 0x68, 0x33, 0xed, 0x35, 0x88}};
inline constexpr UINT32 kSourceCouleur = 1;

enum EtatFlux { kFluxArrete = 0, kFluxEnPause = 1, kFluxEnMarche = 2 };

struct IKsControl : public IUnknown {
    virtual HRESULT STDMETHODCALLTYPE KsProperty(void* prop, ULONG taille_prop, void* donnees, ULONG taille, ULONG* lus) = 0;
    virtual HRESULT STDMETHODCALLTYPE KsMethod(void* methode, ULONG taille_methode, void* donnees, ULONG taille, ULONG* lus) = 0;
    virtual HRESULT STDMETHODCALLTYPE KsEvent(void* evenement, ULONG taille_evt, void* donnees, ULONG taille, ULONG* lus) = 0;
};

struct IMFMediaStream2 : public IMFMediaStream {
    virtual HRESULT STDMETHODCALLTYPE SetStreamState(int etat) = 0;
    virtual HRESULT STDMETHODCALLTYPE GetStreamState(int* etat) = 0;
};

// L'ordre des méthodes est celui de mfvirtualcamera.h : ne pas le changer.
struct IMFVirtualCamera : public IMFAttributes {
    virtual HRESULT STDMETHODCALLTYPE AddDeviceSourceInfo(LPCWSTR info) = 0;
    virtual HRESULT STDMETHODCALLTYPE AddProperty(const void* cle, ULONG type, const BYTE* donnees, ULONG taille) = 0;
    virtual HRESULT STDMETHODCALLTYPE AddRegistryEntry(LPCWSTR nom, LPCWSTR sous_cle, DWORD type, const BYTE* donnees, ULONG taille) = 0;
    virtual HRESULT STDMETHODCALLTYPE Start(IMFAsyncCallback* rappel) = 0;
    virtual HRESULT STDMETHODCALLTYPE Stop() = 0;
    virtual HRESULT STDMETHODCALLTYPE Remove() = 0;
    virtual HRESULT STDMETHODCALLTYPE GetMediaSource(IMFMediaSource** source) = 0;
    virtual HRESULT STDMETHODCALLTYPE SendCameraProperty(const GUID* jeu, ULONG id, ULONG drapeaux, void* prop, ULONG taille_prop,
                                                         void* donnees, ULONG taille, ULONG* lus) = 0;
    virtual HRESULT STDMETHODCALLTYPE CreateSyncEvent(const GUID* jeu, ULONG id, ULONG drapeaux, HANDLE evenement, void** objet) = 0;
    virtual HRESULT STDMETHODCALLTYPE CreateSyncSemaphore(const GUID* jeu, ULONG id, ULONG drapeaux, HANDLE semaphore, LONG ajout,
                                                          void** objet) = 0;
    virtual HRESULT STDMETHODCALLTYPE Shutdown() = 0;
};

using CreerCameraVirtuelle = HRESULT(WINAPI*)(int type, int duree, int acces, LPCWSTR nom, LPCWSTR source, const GUID* categories,
                                              ULONG nombre, IMFVirtualCamera** camera);
