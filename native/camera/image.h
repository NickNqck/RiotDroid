// Images NV12 en plage limitée BT.601 : un plan Y, puis un plan U et V entrelacés à demi-résolution.
#pragma once
#include <cstddef>
#include <cstdint>
#include <cstring>

// Réduit ou agrandit (bilinéaire) un carré BGRA de cote_src pixels, dont les lignes font `pas` octets,
// vers un carré NV12 de cote_dst pixels (pair), sans remplissage.
inline void bgra_vers_nv12(const uint8_t* bgra, int pas, int cote_src, uint8_t* dst, int cote_dst) {
    if (cote_src <= 0 || cote_dst <= 0) return;

    // Position source du centre du pixel i, en virgule fixe 16.16.
    struct Position {
        int a, b, poids;  // les deux pixels voisins et le poids du second, sur 256
    };
    auto position = [cote_src, cote_dst](int i) {
        int64_t p = (int64_t{2} * i + 1) * cote_src * 65536 / (int64_t{2} * cote_dst) - 32768;
        const int64_t fin = int64_t{cote_src - 1} * 65536;
        if (p < 0) p = 0;
        if (p > fin) p = fin;
        const int a = static_cast<int>(p >> 16);
        return Position{a, a + 1 < cote_src ? a + 1 : a, static_cast<int>((p >> 8) & 0xFF)};
    };

    uint8_t* uv = dst + static_cast<size_t>(cote_dst) * cote_dst;
    for (int y = 0; y + 1 < cote_dst; y += 2) {
        for (int x = 0; x + 1 < cote_dst; x += 2) {
            int somme[3] = {0, 0, 0};  // B, V (vert), R des 4 pixels du bloc
            for (int j = 0; j < 2; j++) {
                const Position py = position(y + j);
                const uint8_t* haut = bgra + static_cast<ptrdiff_t>(py.a) * pas;
                const uint8_t* bas = bgra + static_cast<ptrdiff_t>(py.b) * pas;
                for (int i = 0; i < 2; i++) {
                    const Position px = position(x + i);
                    int c[3];
                    for (int k = 0; k < 3; k++) {
                        const int h = haut[px.a * 4 + k] * (256 - px.poids) + haut[px.b * 4 + k] * px.poids;
                        const int b = bas[px.a * 4 + k] * (256 - px.poids) + bas[px.b * 4 + k] * px.poids;
                        c[k] = (h * (256 - py.poids) + b * py.poids + 32768) >> 16;
                        somme[k] += c[k];
                    }
                    dst[static_cast<size_t>(y + j) * cote_dst + x + i] =
                        static_cast<uint8_t>(((66 * c[2] + 129 * c[1] + 25 * c[0] + 128) >> 8) + 16);
                }
            }
            const int b = (somme[0] + 2) / 4, v = (somme[1] + 2) / 4, r = (somme[2] + 2) / 4;
            uint8_t* sortie = uv + static_cast<size_t>(y / 2) * cote_dst + x;
            sortie[0] = static_cast<uint8_t>(((-38 * r - 74 * v + 112 * b + 128) >> 8) + 128);
            sortie[1] = static_cast<uint8_t>(((112 * r - 94 * v - 18 * b + 128) >> 8) + 128);
        }
    }
}

// Tailles d'image proposées, la première par défaut, et place du carré de la zone dans chacune : son côté et
// son bord gauche (il est centré en hauteur).
// En portrait, l'émulateur Android ne garde que la partie GAUCHE de l'image (crop_x = 0), pas le centre :
// hauteur x 3/4 pour une demande 4:3, hauteur x 9/16 pour une demande 16:9. La zone tient entière dans les
// deux, et au milieu de la partie 4:3, celle de Riot Mobile (1280 x 960).
struct Format {
    int l, h, cote, x0;
};
constexpr Format kFormats[] = {{1280, 960, 360, 180}, {1280, 720, 360, 22}, {640, 480, 180, 90}};

// Pose le carré NV12 de côté `cote`, à x0 pixels (pair) de la gauche et centré en hauteur, dans une image
// l x h (dimensions paires) dont les lignes font `pas` octets ; le reste est noir. Image toute noire si
// `carre` est null ou ne tient pas dans l'image.
inline void composer(const uint8_t* carre, int cote, int x0, uint8_t* dst, int pas, int l, int h) {
    uint8_t* uv = dst + static_cast<size_t>(pas) * h;
    for (int y = 0; y < h; y++) std::memset(dst + static_cast<size_t>(pas) * y, 16, l);
    for (int y = 0; y < h / 2; y++) std::memset(uv + static_cast<size_t>(pas) * y, 128, l);
    if (!carre || cote <= 0 || x0 < 0 || x0 % 2 != 0 || cote > l - x0 || cote > h) return;

    // Décalage pair, comme x0, pour garder U et V à leur place.
    const int y0 = ((h - cote) / 2) & ~1;
    for (int y = 0; y < cote; y++)
        std::memcpy(dst + static_cast<size_t>(pas) * (y0 + y) + x0, carre + static_cast<size_t>(cote) * y, cote);
    const uint8_t* carre_uv = carre + static_cast<size_t>(cote) * cote;
    for (int y = 0; y < cote / 2; y++)
        std::memcpy(uv + static_cast<size_t>(pas) * (y0 / 2 + y) + x0, carre_uv + static_cast<size_t>(cote) * y, cote);
}
