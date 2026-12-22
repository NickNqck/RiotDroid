// Échange d'images entre l'assistant (qui écrit) et la DLL de la webcam (qui lit), par un fichier projeté
// en mémoire : un en-tête de 64 octets, puis une image NV12 carrée.
// Le fichier est modifiable par l'utilisateur et lu par un service de Windows : rien de ce qu'il contient
// n'est fiable. Une valeur vérifiée est d'abord copiée, puis n'est plus jamais relue.
#pragma once
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <new>

constexpr uint32_t kMagie = 0x31434452;  // "RDC1"
constexpr uint32_t kVersion = 2;
constexpr int kCoteMax = 360;
constexpr size_t kTailleImage = kCoteMax * kCoteMax * 3 / 2;

// Les dates sont en millisecondes, lues sur la même horloge par les deux côtés ; 0 = jamais.
struct Entete {
    uint32_t magie, version;
    std::atomic<uint32_t> sequence;      // impaire pendant une écriture
    std::atomic<uint32_t> cote;          // côté de l'image présente
    std::atomic<uint64_t> image_ms;      // date de l'image (assistant)
    std::atomic<uint64_t> demande_ms;    // dernière demande d'image (DLL)
    std::atomic<uint32_t> cote_demande;  // un côté de kFormats (DLL)
    uint32_t reserve[7];
};
static_assert(sizeof(Entete) == 64, "l'en-tête fait 64 octets");
static_assert(std::atomic<uint32_t>::is_always_lock_free && std::atomic<uint64_t>::is_always_lock_free,
              "les atomiques doivent fonctionner entre deux processus");

constexpr size_t kTailleFichier = sizeof(Entete) + kTailleImage;

// Une image a un côté pair, non nul, d'au plus kCoteMax.
inline bool cote_valide(int cote) { return cote > 0 && cote <= kCoteMax && cote % 2 == 0; }

// Vrai si `date` existe et s'écarte de moins de `delai` de `maintenant`. Une date un peu en avance est
// normale : l'autre côté a pu écrire après la prise d'heure du lecteur.
inline bool date_proche(uint64_t date, uint64_t maintenant, uint64_t delai) {
    const uint64_t ecart = maintenant > date ? maintenant - date : date - maintenant;
    return date != 0 && ecart < delai;
}

// `base` : début du fichier, de kTailleFichier octets.
inline void initialiser(void* base) {
    Entete* e = new (base) Entete;
    e->sequence.store(0);
    e->cote.store(0);
    e->image_ms.store(0);
    e->demande_ms.store(0);
    e->cote_demande.store(kCoteMax);
    std::memset(e->reserve, 0, sizeof e->reserve);
    e->version = kVersion;
    e->magie = kMagie;
}

// Un seul écrivain à la fois. Un côté invalide est ignoré.
inline void ecrire_image(void* base, const uint8_t* nv12, int cote, uint64_t maintenant_ms) {
    if (!cote_valide(cote)) return;
    Entete* e = static_cast<Entete*>(base);
    // Impaire même si une écriture précédente a été interrompue.
    const uint32_t pendant = e->sequence.load(std::memory_order_relaxed) | 1;
    e->sequence.store(pendant, std::memory_order_relaxed);
    std::atomic_thread_fence(std::memory_order_release);
    std::memcpy(static_cast<uint8_t*>(base) + sizeof(Entete), nv12, static_cast<size_t>(cote) * cote * 3 / 2);
    e->cote.store(static_cast<uint32_t>(cote), std::memory_order_relaxed);
    e->image_ms.store(maintenant_ms, std::memory_order_relaxed);
    e->sequence.store(pendant + 1, std::memory_order_release);
}

// Copie dans `dst` (cote_voulu x cote_voulu x 3 / 2 octets) une image entière de ce côté, datant de 2 s au
// plus. `taille` : octets réellement projetés. En cas de refus, le contenu de `dst` est indéterminé.
inline bool lire_image(const void* base, size_t taille, int cote_voulu, uint64_t maintenant_ms, uint8_t* dst) {
    if (!base || taille < kTailleFichier || !cote_valide(cote_voulu)) return false;
    const Entete* e = static_cast<const Entete*>(base);
    const uint32_t magie = e->magie, version = e->version;
    if (magie != kMagie || version != kVersion) return false;

    const size_t octets = static_cast<size_t>(cote_voulu) * cote_voulu * 3 / 2;
    for (int essai = 0; essai < 3; essai++) {
        const uint32_t sequence = e->sequence.load(std::memory_order_acquire);
        if (sequence & 1) continue;
        const uint32_t cote = e->cote.load(std::memory_order_relaxed);
        const uint64_t date = e->image_ms.load(std::memory_order_relaxed);
        if (cote != static_cast<uint32_t>(cote_voulu) || !date_proche(date, maintenant_ms, 2001)) return false;
        std::memcpy(dst, static_cast<const uint8_t*>(base) + sizeof(Entete), octets);
        std::atomic_thread_fence(std::memory_order_acquire);
        if (e->sequence.load(std::memory_order_relaxed) == sequence) return true;
    }
    return false;
}

inline void demander(void* base, int cote, uint64_t maintenant_ms) {
    Entete* e = static_cast<Entete*>(base);
    e->cote_demande.store(static_cast<uint32_t>(cote));
    e->demande_ms.store(maintenant_ms);
}

// Demande de moins de 1000 ms.
inline bool demande_active(const void* base, uint64_t maintenant_ms) {
    return date_proche(static_cast<const Entete*>(base)->demande_ms.load(), maintenant_ms, 1000);
}
