// Zone filmée autour de la souris et cadre qui la délimite (pixels réels).
#pragma once
#include <algorithm>
#include <string_view>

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

// Une ligne « ZONE <n>\n » reçue en direct : la zone (200 à 1000), ou -1 si la ligne est refusée
// (incomplète, mal formée ou hors bornes).
inline int lire_zone(std::string_view ligne) {
    constexpr std::string_view debut = "ZONE ";
    if (ligne.size() <= debut.size() || ligne.back() != '\n' || ligne.substr(0, debut.size()) != debut) return -1;
    const std::string_view chiffres = ligne.substr(debut.size(), ligne.size() - debut.size() - 1);
    if (chiffres.empty() || chiffres.size() > 4) return -1;
    int valeur = 0;
    for (char c : chiffres) {
        if (c < '0' || c > '9') return -1;
        valeur = valeur * 10 + (c - '0');
    }
    return valeur >= 200 && valeur <= 1000 ? valeur : -1;
}
