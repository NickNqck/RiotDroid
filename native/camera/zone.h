// Zone filmée autour de la souris et cadre qui la délimite (pixels réels).
#pragma once
#include <algorithm>

// x, y : coin haut gauche (négatifs sur un écran à gauche ou au-dessus) ; l, h : largeur et hauteur.
struct Rect {
    int x, y, l, h;
};

// Épaisseur du cadre.
constexpr int kBord = 3;

// Carré centré sur la souris, décalé pour que la zone et son cadre restent entiers dans l'écran.
// Le côté est réduit si l'écran est trop petit.
inline Rect zone_pour(int souris_x, int souris_y, Rect ecran, int cote) {
    cote = std::max(0, std::min(cote, std::min(ecran.l, ecran.h) - 2 * kBord));
    auto placer = [cote](int souris, int debut, int longueur) {
        return std::max(debut + kBord, std::min(souris - cote / 2, debut + longueur - kBord - cote));
    };
    return {placer(souris_x, ecran.x, ecran.l), placer(souris_y, ecran.y, ecran.h), cote, cote};
}

inline Rect cadre_de(Rect zone) {
    return {zone.x - kBord, zone.y - kBord, zone.l + 2 * kBord, zone.h + 2 * kBord};
}
