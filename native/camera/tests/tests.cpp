// Tests des en-têtes portables de la caméra : lance native/camera/tests/run.sh.
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <thread>
#include <vector>

#include "../image.h"
#include "../partage.h"
#include "../zone.h"

#define VERIFIE(cond)                                                              \
    do {                                                                           \
        if (!(cond)) {                                                             \
            std::fprintf(stderr, "%s:%d : échec de %s\n", __FILE__, __LINE__, #cond); \
            std::exit(1);                                                          \
        }                                                                          \
    } while (0)

using Octets = std::vector<uint8_t>;

static bool tous(const uint8_t* p, size_t n, uint8_t valeur) {
    for (size_t i = 0; i < n; i++)
        if (p[i] != valeur) return false;
    return true;
}

// ---------------------------------------------------------------- zone
// La zone demandée en direct : une ligne « ZONE <n> » complète, entre 200 et 1000 ; sinon refusée (-1).
static void zone_lue_par_ligne() {
    VERIFIE(lire_zone("ZONE 600\n") == 600);
    VERIFIE(lire_zone("ZONE 200\n") == 200);
    VERIFIE(lire_zone("ZONE 5\n") == -1);
    VERIFIE(lire_zone("ZONE 1001\n") == -1);
    VERIFIE(lire_zone("x\n") == -1);
    VERIFIE(lire_zone("ZONE 600") == -1);
    VERIFIE(lire_zone("ZONE \n") == -1);
}

static void zone_au_centre() {
    Rect z = zone_pour(960, 540, {0, 0, 1920, 1080}, 400);
    VERIFIE(z.x == 760 && z.y == 340 && z.l == 400 && z.h == 400);
    Rect c = cadre_de(z);
    VERIFIE(c.x == 757 && c.y == 337 && c.l == 406 && c.h == 406);
}
static void zone_coin() {
    Rect z = zone_pour(0, 0, {0, 0, 1920, 1080}, 400);
    VERIFIE(z.x == 3 && z.y == 3 && z.l == 400 && z.h == 400);
}
static void zone_bord_droit() {
    Rect z = zone_pour(1919, 1079, {0, 0, 1920, 1080}, 400);
    VERIFIE(z.x + z.l == 1917 && z.y + z.h == 1077);
}
static void zone_ecran_gauche() {
    Rect z = zone_pour(-2559, 10, {-2560, 0, 2560, 1440}, 400);
    VERIFIE(z.x == -2557 && z.y == 3);
}
static void zone_trop_grande() {
    Rect z = zone_pour(400, 300, {0, 0, 800, 600}, 1000);
    VERIFIE(z.l == 594 && z.h == 594 && z.x == 103 && z.y == 3);
}
static void zone_ecran_minuscule() {
    Rect z = zone_pour(2, 2, {0, 0, 4, 4}, 400);
    VERIFIE(z.l == 0 && z.h == 0);
}

// ---------------------------------------------------------------- image
static void image_blanche() {
    Octets src(4 * 4 * 4, 255), dst(8 * 8 * 3 / 2, 0);
    bgra_vers_nv12(src.data(), 4 * 4, 4, dst.data(), 8);
    VERIFIE(tous(dst.data(), 64, 235));
    VERIFIE(tous(dst.data() + 64, 32, 128));
}

// Vérifie l'ordre BGRA et l'ordre U puis V : du rouge pur et du bleu pur.
static void image_couleurs() {
    const uint8_t rouge[4] = {0, 0, 255, 255}, bleu[4] = {255, 0, 0, 255};
    uint8_t dst[2 * 2 * 3 / 2];
    Octets src;
    for (int i = 0; i < 4; i++) src.insert(src.end(), rouge, rouge + 4);
    bgra_vers_nv12(src.data(), 8, 2, dst, 2);
    VERIFIE(dst[0] == 82 && dst[3] == 82 && dst[4] == 90 && dst[5] == 240);
    src.clear();
    for (int i = 0; i < 4; i++) src.insert(src.end(), bleu, bleu + 4);
    bgra_vers_nv12(src.data(), 8, 2, dst, 2);
    VERIFIE(dst[0] == 41 && dst[3] == 41 && dst[4] == 240 && dst[5] == 110);
}

static void image_motif() {
    // Moitié gauche noire, droite blanche, 400 -> 720. Les lignes source ont un remplissage (pas > largeur).
    const int pas = 400 * 4 + 16;
    Octets src(pas * 400, 0), dst(720 * 720 * 3 / 2, 7);
    for (int y = 0; y < 400; y++) std::memset(&src[y * pas + 200 * 4], 255, 200 * 4);
    bgra_vers_nv12(src.data(), pas, 400, dst.data(), 720);
    auto y = [&](int x, int l) { return dst[l * 720 + x]; };
    VERIFIE(y(0, 0) == 16 && y(719, 0) == 235 && y(300, 360) == 16 && y(420, 360) == 235);
    VERIFIE(y(0, 719) == 16 && y(719, 719) == 235);
    VERIFIE(tous(dst.data() + 720 * 720, 720 * 360, 128));
}

// L'émulateur, en portrait, ne garde que la partie gauche de l'image : hauteur x 3/4 si l'appli demande du
// 4:3, hauteur x 9/16 si elle demande du 16:9. La zone entière doit tenir dans les deux cas.
static void zone_dans_la_partie_gardee() {
    int vus = 0;
    for (const Format& f : kFormats) {
        const int l = f.l, h = f.h, pas = l + 64;
        VERIFIE(f.cote % 2 == 0 && f.x0 % 2 == 0 && f.cote <= kCoteMax);
        VERIFIE(f.x0 >= 0 && f.x0 + f.cote <= h * 9 / 16);
        Octets carre(f.cote * f.cote * 3 / 2, 235), dst(pas * h * 3 / 2, 7);
        composer(carre.data(), f.cote, f.x0, dst.data(), pas, l, h);
        int zone = 0, gardes = 0;
        for (int y = 0; y < h; y++)
            for (int x = 0; x < l; x++)
                if (dst[y * pas + x] == 235) { zone++; gardes += x < h * 9 / 16; }
        VERIFIE(zone == f.cote * f.cote && gardes == zone);
        vus++;
    }
    VERIFIE(vus == 3);
    // Riot Mobile demande du 1280 x 960 et vise le centre des 720 pixels gardés.
    VERIFIE(kFormats[0].l == 1280 && kFormats[0].h == 960 && 2 * kFormats[0].x0 + kFormats[0].cote == 720);
}

static void composer_place() {
    const int pas = 1344;
    Octets carre(360 * 360 * 3 / 2, 235), dst(pas * 960 * 3 / 2, 7);
    std::memset(&carre[360 * 360], 90, 360 * 180);
    composer(carre.data(), 360, 180, dst.data(), pas, 1280, 960);
    auto y = [&](int x, int l) { return dst[l * pas + x]; };
    VERIFIE(y(179, 300) == 16 && y(180, 300) == 235 && y(539, 659) == 235 && y(540, 300) == 16);
    VERIFIE(y(180, 299) == 16 && y(180, 660) == 16);
    const uint8_t* uv = &dst[pas * 960];
    VERIFIE(uv[150 * pas + 179] == 128 && uv[150 * pas + 180] == 90 && uv[329 * pas + 539] == 90 && uv[330 * pas + 180] == 128);
    VERIFIE(y(1280, 0) == 7 && uv[1280] == 7);  // le remplissage des lignes n'est pas touché
}

static void composer_vide() {
    Octets dst(640 * 480 * 3 / 2, 7);
    composer(nullptr, 180, 90, dst.data(), 640, 640, 480);
    VERIFIE(tous(dst.data(), 640 * 480, 16));
    VERIFIE(tous(dst.data() + 640 * 480, 640 * 240, 128));
}

static void composer_trop_grand() {
    Octets carre(720 * 720 * 3 / 2, 235), dst(640 * 480 * 3 / 2, 7);
    composer(carre.data(), 720, 0, dst.data(), 640, 640, 480);
    VERIFIE(tous(dst.data(), 640 * 480, 16));
    VERIFIE(tous(dst.data() + 640 * 480, 640 * 240, 128));
}

// ---------------------------------------------------------------- échange
// Fichier d'échange simulé, aligné comme une projection en mémoire.
struct Fichier {
    std::vector<uint64_t> mots = std::vector<uint64_t>((kTailleFichier + 7) / 8, 0);
    void* base() { return mots.data(); }
    Entete* entete() { return static_cast<Entete*>(base()); }
};

static Octets motif(int cote) {
    Octets v(static_cast<size_t>(cote) * cote * 3 / 2);
    for (size_t i = 0; i < v.size(); i++) v[i] = static_cast<uint8_t>(i * 7 + i / 251);
    return v;
}

// Un fichier contenant une image écrite à 1000.
static Fichier fichier_avec_image(int cote) {
    Fichier f;
    initialiser(f.base());
    ecrire_image(f.base(), motif(cote).data(), cote, 1000);
    return f;
}

static bool lit(Fichier& f, int cote, uint64_t maintenant, size_t taille = kTailleFichier) {
    Octets dst(static_cast<size_t>(cote) * cote * 3 / 2);
    return lire_image(f.base(), taille, cote, maintenant, dst.data());
}

static void lecture_normale() {
    static_assert(sizeof(Entete) == 64, "l'en-tête fait 64 octets");
    Fichier f = fichier_avec_image(360);
    Octets src = motif(360), dst(kTailleImage, 0);
    VERIFIE(lire_image(f.base(), kTailleFichier, 360, 1500, dst.data()));
    VERIFIE(std::memcmp(dst.data(), src.data(), kTailleImage) == 0);
    VERIFIE(lit(f, 360, 3000));  // 2 s pile : encore récente
    VERIFIE(lit(f, 360, 990));   // écrite juste après la prise d'heure du lecteur
}
static void lecture_petite() {
    Fichier f = fichier_avec_image(180);
    Octets src = motif(180), dst(src.size(), 0);  // tampon juste assez grand pour 180
    VERIFIE(lire_image(f.base(), kTailleFichier, 180, 1500, dst.data()));
    VERIFIE(dst == src);
}
static void lecture_absente() {
    Fichier f;
    VERIFIE(!lit(f, 360, 1500));  // fichier rempli de zéros
    initialiser(f.base());
    VERIFIE(!lit(f, 360, 1500));  // initialisé, sans image
    uint8_t dst[1];
    VERIFIE(!lire_image(nullptr, kTailleFichier, 360, 1500, dst));
}
static void lecture_perimee() {
    Fichier f = fichier_avec_image(360);
    VERIFIE(!lit(f, 360, 3001));
    f.entete()->image_ms.store(UINT64_MAX);
    VERIFIE(!lit(f, 360, 1500));  // date absurde dans le futur
}
static void lecture_autre_cote() {
    Fichier f = fichier_avec_image(360);
    VERIFIE(!lit(f, 180, 1500));
}
static void lecture_corrompue() {
    {
        Fichier f = fichier_avec_image(360);
        f.entete()->magie = 0;
        VERIFIE(!lit(f, 360, 1500));
    }
    {
        Fichier f = fichier_avec_image(360);
        f.entete()->version = kVersion + 1;
        VERIFIE(!lit(f, 360, 1500));
    }
    {
        Fichier f = fichier_avec_image(360);
        VERIFIE(!lit(f, 360, 1500, kTailleFichier - 1));
    }
    {
        // Tampons réellement courts : l'analyseur d'adresses signale toute lecture au-delà.
        Fichier f = fichier_avec_image(360);
        for (size_t taille : {size_t{0}, size_t{8}, sizeof(Entete), sizeof(Entete) + 100}) {
            Octets court(static_cast<const uint8_t*>(f.base()), static_cast<const uint8_t*>(f.base()) + taille);
            Octets dst(kTailleImage);
            VERIFIE(!lire_image(court.data(), court.size(), 360, 1500, dst.data()));
        }
    }
    {
        Fichier f = fichier_avec_image(360);
        f.entete()->cote.store(100000);
        VERIFIE(!lit(f, 360, 1500));
    }
    {
        // Côté annoncé et demandé trop grands, ou impairs, ou nuls : rien n'est copié.
        for (int cote : {362, 100000, 359, 0, -2}) {
            Fichier f = fichier_avec_image(360);
            f.entete()->cote.store(static_cast<uint32_t>(cote));
            uint8_t dst[1];
            VERIFIE(!lire_image(f.base(), kTailleFichier, cote, 1500, dst));
        }
    }
    {
        Fichier f = fichier_avec_image(360);
        f.entete()->sequence.fetch_add(1);
        VERIFIE(!lit(f, 360, 1500));
    }
}

// Un assistant tué en pleine écriture laisse une séquence impaire : l'écriture suivante répare.
static void lecture_apres_ecriture_interrompue() {
    Fichier f = fichier_avec_image(360);
    f.entete()->sequence.store(UINT32_MAX);
    ecrire_image(f.base(), motif(360).data(), 360, 2000);
    VERIFIE(f.entete()->sequence.load() % 2 == 0);
    VERIFIE(lit(f, 360, 2000));
}

static void ecriture_refuse_cote_invalide() {
    Fichier f = fichier_avec_image(180);
    const uint32_t avant = f.entete()->sequence.load();
    uint8_t src[1] = {0};
    for (int cote : {0, -2, 359, 362, 100000}) ecrire_image(f.base(), src, cote, 2000);
    VERIFIE(f.entete()->sequence.load() == avant && f.entete()->cote.load() == 180);
}

// Une lecture acceptée ne mélange jamais deux images.
static void lecture_concurrente() {
    Fichier f;
    initialiser(f.base());
    const Octets a(180 * 180 * 3 / 2, 1), b(180 * 180 * 3 / 2, 2);
    ecrire_image(f.base(), a.data(), 180, 1000);
    std::atomic<bool> fini{false};
    std::thread ecrivain([&] {
        for (int i = 0; !fini.load(); i++) ecrire_image(f.base(), (i % 2 ? a : b).data(), 180, 1000);
    });
    Octets dst(a.size());
    bool coherent = true;
    for (int i = 0; i < 2000; i++)
        if (lire_image(f.base(), kTailleFichier, 180, 1000, dst.data()))
            coherent = coherent && (dst == a || dst == b);
    fini = true;
    ecrivain.join();
    VERIFIE(coherent);
}

static void demande_delai() {
    Fichier f;
    initialiser(f.base());
    VERIFIE(!demande_active(f.base(), 500));  // aucune demande, même juste après le démarrage de Windows
    demander(f.base(), 180, 1000);
    VERIFIE(f.entete()->cote_demande.load() == 180);
    VERIFIE(demande_active(f.base(), 1999) && !demande_active(f.base(), 2000) && !demande_active(f.base(), 2001));
    VERIFIE(demande_active(f.base(), 990));
    f.entete()->demande_ms.store(UINT64_MAX);
    VERIFIE(!demande_active(f.base(), 1500));
}

int main() {
    zone_au_centre();
    zone_coin();
    zone_bord_droit();
    zone_ecran_gauche();
    zone_trop_grande();
    zone_ecran_minuscule();
    image_blanche();
    image_couleurs();
    image_motif();
    zone_dans_la_partie_gardee();
    composer_place();
    composer_vide();
    composer_trop_grand();
    lecture_normale();
    lecture_petite();
    lecture_absente();
    lecture_perimee();
    lecture_autre_cote();
    lecture_corrompue();
    lecture_apres_ecriture_interrompue();
    ecriture_refuse_cote_invalide();
    lecture_concurrente();
    demande_delai();
    zone_lue_par_ligne();
    std::puts("Tous les tests passent.");
}
