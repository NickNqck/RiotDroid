#!/usr/bin/env python3
"""Écrit LICENCES-TIERCES.txt, les licences de ce que contiennent les programmes de RiotDroid.

    python3 tools/licences.py              écrit le fichier
    python3 tools/licences.py --verifier   sort en erreur s'il n'est pas à jour

La sortie ne dépend que de Cargo.lock et du dépôt : ni date ni chemin local.
"""

import json
import re
import subprocess
import sys
from pathlib import Path

RACINE = Path(__file__).resolve().parent.parent
SORTIE = RACINE / "LICENCES-TIERCES.txt"
POLICE = RACINE / "assets" / "polices" / "OFL.txt"
PROTO = RACINE / "proto" / "emulator_controller.proto"

ACCEPTEES = {
    "MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "0BSD",
    "BSL-1.0", "Unicode-3.0", "Unlicense", "MPL-2.0", "CDLA-Permissive-2.0",
    "OFL-1.1", "Ubuntu-font-1.0",
}

# Textes de licence dont le nom ne commence pas comme les autres : les polices
# d'egui, contenues dans la fenêtre des comptes.
AUTRES_TEXTES = {
    "epaint_default_fonts": (
        "fonts/OFL.txt",
        "fonts/UFL.txt",
        "fonts/Hack-Regular.txt",
        "fonts/egui-icons.txt",
        "fonts/emoji-icon-font-mit-license.txt",
    ),
}

# Paquet dont le fichier LICENSE donne le texte d'Apache-2.0 pour le fichier proto.
PAQUET_APACHE = "prost"

# LICENSE-MIT du dépôt rust-lang/rust (bibliothèque standard), recopié ici pour
# que la sortie ne dépende pas de la boîte à outils installée.
RUST_MIT = """Copyright (c) The Rust Project Contributors

Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE."""

# LICENSE-MIT des paquets « MIT OR Apache-2.0 » dont l'archive publiée ne contient
# aucun fichier de licence, recopiés de leur dépôt au commit que l'archive indique
# (.cargo_vcs_info.json).

# github.com/emilk/egui, commit 4c9460b
EGUI_MIT = """Copyright (c) 2018-2021 Emil Ernerfeldt <emil.ernerfeldt@gmail.com>

Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE."""

# github.com/AccessKit/accesskit, commit f302622 (le fichier n'a pas de ligne de droits)
ACCESSKIT_MIT = """Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE."""

# github.com/aclysma/profiling, commit 8271551
PROFILING_MIT = """MIT License

Copyright (c) 2020 Philip Degarmo and other contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""

TEXTES_ABSENTS = {
    "accesskit": ACCESSKIT_MIT,
    "ecolor": EGUI_MIT,
    "eframe": EGUI_MIT,
    "egui": EGUI_MIT,
    "egui-winit": EGUI_MIT,
    "egui_glow": EGUI_MIT,
    "egui_system_font_provider": EGUI_MIT,
    "emath": EGUI_MIT,
    "epaint": EGUI_MIT,
    "profiling": PROFILING_MIT,
}

# LICENSE.chromium, absent de l'archive d'accesskit, recopié sans changement de
# github.com/AccessKit/accesskit au commit f3026222559c7f5f46d8f25cb7404de68eb149f0.
# Le code qui le cite est dans accesskit-0.25.2/src/lib.rs (lignes 6 à 9) ;
# accesskit_consumer, s'il est un jour livré, cite le même.
CHROMIUM_VERSION = "0.25.2"
CHROMIUM = """// Copyright 2015 The Chromium Authors. All rights reserved.
//
// Redistribution and use in source and binary forms, with or without
// modification, are permitted provided that the following conditions are
// met:
//
//    * Redistributions of source code must retain the above copyright
// notice, this list of conditions and the following disclaimer.
//    * Redistributions in binary form must reproduce the above
// copyright notice, this list of conditions and the following disclaimer
// in the documentation and/or other materials provided with the
// distribution.
//    * Neither the name of Google Inc. nor the names of its
// contributors may be used to endorse or promote products derived from
// this software without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
// "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
// LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
// A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
// OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
// SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
// LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
// DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
// THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
// (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
// OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE."""

# Texte de COPYING.MinGW-w64-runtime.txt (mingw-w64 11.0.1).
MINGW = r"""
MinGW-w64 runtime licensing
***************************

This program or library was built using MinGW-w64 and statically
linked against the MinGW-w64 runtime. Some parts of the runtime
are under licenses which require that the copyright and license
notices are included when distributing the code in binary form.
These notices are listed below.


========================
Overall copyright notice
========================

Copyright (c) 2009, 2010, 2011, 2012, 2013 by the mingw-w64 project

This license has been certified as open source. It has also been designated
as GPL compatible by the Free Software Foundation (FSF).

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

   1. Redistributions in source code must retain the accompanying copyright
      notice, this list of conditions, and the following disclaimer.
   2. Redistributions in binary form must reproduce the accompanying
      copyright notice, this list of conditions, and the following disclaimer
      in the documentation and/or other materials provided with the
      distribution.
   3. Names of the copyright holders must not be used to endorse or promote
      products derived from this software without prior written permission
      from the copyright holders.
   4. The right to distribute this software or to use it for any purpose does
      not give you the right to use Servicemarks (sm) or Trademarks (tm) of
      the copyright holders.  Use of them is covered by separate agreement
      with the copyright holders.
   5. If any files are modified, you must cause the modified files to carry
      prominent notices stating that you changed the files and the date of
      any change.

Disclaimer

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS ``AS IS'' AND ANY EXPRESSED
OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES
OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO
EVENT SHALL THE COPYRIGHT HOLDERS BE LIABLE FOR ANY DIRECT, INDIRECT,
INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA,
OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE,
EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

========================================
getopt, getopt_long, and getop_long_only
========================================

Copyright (c) 2002 Todd C. Miller <Todd.Miller@courtesan.com>

Permission to use, copy, modify, and distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.

Sponsored in part by the Defense Advanced Research Projects
Agency (DARPA) and Air Force Research Laboratory, Air Force
Materiel Command, USAF, under agreement number F39502-99-1-0512.

        *       *       *       *       *       *       *

Copyright (c) 2000 The NetBSD Foundation, Inc.
All rights reserved.

This code is derived from software contributed to The NetBSD Foundation
by Dieter Baron and Thomas Klausner.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:
 1. Redistributions of source code must retain the above copyright
    notice, this list of conditions and the following disclaimer.
 2. Redistributions in binary form must reproduce the above copyright
    notice, this list of conditions and the following disclaimer in the
    documentation and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE NETBSD FOUNDATION, INC. AND CONTRIBUTORS
``AS IS'' AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED
TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR
PURPOSE ARE DISCLAIMED.  IN NO EVENT SHALL THE FOUNDATION OR CONTRIBUTORS
BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR
CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF
SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS
INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN
CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE)
ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
POSSIBILITY OF SUCH DAMAGE.


===============================================================
gdtoa: Converting between IEEE floating point numbers and ASCII
===============================================================

The author of this software is David M. Gay.

Copyright (C) 1997, 1998, 1999, 2000, 2001 by Lucent Technologies
All Rights Reserved

Permission to use, copy, modify, and distribute this software and
its documentation for any purpose and without fee is hereby
granted, provided that the above copyright notice appear in all
copies and that both that the copyright notice and this
permission notice and warranty disclaimer appear in supporting
documentation, and that the name of Lucent or any of its entities
not be used in advertising or publicity pertaining to
distribution of the software without specific, written prior
permission.

LUCENT DISCLAIMS ALL WARRANTIES WITH REGARD TO THIS SOFTWARE,
INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS.
IN NO EVENT SHALL LUCENT OR ANY OF ITS ENTITIES BE LIABLE FOR ANY
SPECIAL, INDIRECT OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER
IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF
THIS SOFTWARE.

        *       *       *       *       *       *       *

The author of this software is David M. Gay.

Copyright (C) 2005 by David M. Gay
All Rights Reserved

Permission to use, copy, modify, and distribute this software and its
documentation for any purpose and without fee is hereby granted,
provided that the above copyright notice appear in all copies and that
both that the copyright notice and this permission notice and warranty
disclaimer appear in supporting documentation, and that the name of
the author or any of his current or former employers not be used in
advertising or publicity pertaining to distribution of the software
without specific, written prior permission.

THE AUTHOR DISCLAIMS ALL WARRANTIES WITH REGARD TO THIS SOFTWARE,
INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS.  IN
NO EVENT SHALL THE AUTHOR OR ANY OF HIS CURRENT OR FORMER EMPLOYERS BE
LIABLE FOR ANY SPECIAL, INDIRECT OR CONSEQUENTIAL DAMAGES OR ANY
DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS,
WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS
SOFTWARE.

        *       *       *       *       *       *       *

The author of this software is David M. Gay.

Copyright (C) 2004 by David M. Gay.
All Rights Reserved
Based on material in the rest of /netlib/fp/gdota.tar.gz,
which is copyright (C) 1998, 2000 by Lucent Technologies.

Permission to use, copy, modify, and distribute this software and
its documentation for any purpose and without fee is hereby
granted, provided that the above copyright notice appear in all
copies and that both that the copyright notice and this
permission notice and warranty disclaimer appear in supporting
documentation, and that the name of Lucent or any of its entities
not be used in advertising or publicity pertaining to
distribution of the software without specific, written prior
permission.

LUCENT DISCLAIMS ALL WARRANTIES WITH REGARD TO THIS SOFTWARE,
INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS.
IN NO EVENT SHALL LUCENT OR ANY OF ITS ENTITIES BE LIABLE FOR ANY
SPECIAL, INDIRECT OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER
IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF
THIS SOFTWARE.


=========================
Parts of the math library
=========================

Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.

Developed at SunSoft, a Sun Microsystems, Inc. business.
Permission to use, copy, modify, and distribute this
software is freely granted, provided that this notice
is preserved.

        *       *       *       *       *       *       *

Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.

Developed at SunPro, a Sun Microsystems, Inc. business.
Permission to use, copy, modify, and distribute this
software is freely granted, provided that this notice
is preserved.

        *       *       *       *       *       *       *

FIXME: Cephes math lib
Copyright (C) 1984-1998 Stephen L. Moshier

It sounds vague, but as to be found at
<http://lists.debian.org/debian-legal/2004/12/msg00295.html>, it gives an
impression that the author could be willing to give an explicit
permission to distribute those files e.g. under a BSD style license. So
probably there is no problem here, although it could be good to get a
permission from the author and then add a license into the Cephes files
in MinGW runtime. At least on follow-up it is marked that debian sees the
version a-like BSD one. As MinGW.org (where those cephes parts are coming
from) distributes them now over 6 years, it should be fine.

===================================
Headers and IDLs imported from Wine
===================================

Some header and IDL files were imported from the Wine project. These files
are prominent maked in source. Their copyright belongs to contributors and
they are distributed under LGPL license.

Disclaimer

This library is free software; you can redistribute it and/or
modify it under the terms of the GNU Lesser General Public
License as published by the Free Software Foundation; either
version 2.1 of the License, or (at your option) any later version.

This library is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the GNU
Lesser General Public License for more details.
"""

GCC = r"""
GCC RUNTIME LIBRARY EXCEPTION

Version 3.1, 31 March 2009

Copyright (C) 2009 Free Software Foundation, Inc. <http://fsf.org/>

Everyone is permitted to copy and distribute verbatim copies of this
license document, but changing it is not allowed.

This GCC Runtime Library Exception ("Exception") is an additional
permission under section 7 of the GNU General Public License, version
3 ("GPLv3"). It applies to a given file (the "Runtime Library") that
bears a notice placed by the copyright holder of the file stating that
the file is governed by GPLv3 along with this Exception.

When you use GCC to compile a program, GCC may combine portions of
certain GCC header files and runtime libraries with the compiled
program. The purpose of this Exception is to allow compilation of
non-GPL (including proprietary) programs to use, in this way, the
header files and runtime libraries covered by this Exception.

0. Definitions.

A file is an "Independent Module" if it either requires the Runtime
Library for execution after a Compilation Process, or makes use of an
interface provided by the Runtime Library, but is not otherwise based
on the Runtime Library.

"GCC" means a version of the GNU Compiler Collection, with or without
modifications, governed by version 3 (or a specified later version) of
the GNU General Public License (GPL) with the option of using any
subsequent versions published by the FSF.

"GPL-compatible Software" is software whose conditions of propagation,
modification and use would permit combination with GCC in accord with
the license of GCC.

"Target Code" refers to output from any compiler for a real or virtual
target processor architecture, in executable form or suitable for
input to an assembler, loader, linker and/or execution
phase. Notwithstanding that, Target Code does not include data in any
format that is used as a compiler intermediate representation, or used
for producing a compiler intermediate representation.

The "Compilation Process" transforms code entirely represented in
non-intermediate languages designed for human-written code, and/or in
Java Virtual Machine byte code, into Target Code. Thus, for example,
use of source code generators and preprocessors need not be considered
part of the Compilation Process, since the Compilation Process can be
understood as starting with the output of the generators or
preprocessors.

A Compilation Process is "Eligible" if it is done using GCC, alone or
with other GPL-compatible software, or if it is done without using any
work based on GCC. For example, using non-GPL-compatible Software to
optimize any GCC intermediate representations would not qualify as an
Eligible Compilation Process.

1. Grant of Additional Permission.

You have permission to propagate a work of Target Code formed by
combining the Runtime Library with Independent Modules, even if such
propagation would otherwise violate the terms of GPLv3, provided that
all Target Code was generated by Eligible Compilation Processes. You
may then convey such a combination under terms of your choice,
consistent with the licensing of the Independent Modules.

2. No Weakening of GCC Copyleft.

The availability of this Exception does not imply any general
presumption that third-party software is unaffected by the copyleft
requirements of the license of GCC.
"""


def arret(message):
    sys.exit(f"tools/licences.py : {message}")


def acceptee(expression):
    """Vrai si l'expression SPDX peut être respectée avec les seules licences de la liste."""
    mots = re.findall(r"[()]|[^\s()]+", expression.replace("/", " OR "))

    def ou():
        resultat = et()
        while mots and mots[0] == "OR":
            mots.pop(0)
            resultat = et() or resultat
        return resultat

    def et():
        resultat = terme()
        while mots and mots[0] == "AND":
            mots.pop(0)
            resultat = terme() and resultat
        return resultat

    def terme():
        if not mots:
            return False
        mot = mots.pop(0)
        if mot == "(":
            resultat = ou()
            if not mots or mots.pop(0) != ")":
                return False
            return resultat
        return mot in ACCEPTEES

    # Tout ce qui reste (« WITH … », par exemple) n'est pas compris : refusé.
    return ou() and not mots


def normaliser(texte):
    """Fins de ligne et espaces de fin identiques quel que soit l'ordinateur."""
    lignes = [ligne.rstrip() for ligne in texte.replace("\r\n", "\n").split("\n")]
    return "\n".join(lignes).strip("\n")


def paquets():
    """Les dépendances normales (ni build ni test) de l'exe Windows."""
    commande = [
        "cargo", "metadata", "--locked", "--format-version", "1",
        "--filter-platform", "x86_64-pc-windows-msvc",
    ]
    sortie = subprocess.run(commande, cwd=RACINE, stdout=subprocess.PIPE, check=True).stdout
    donnees = json.loads(sortie.decode("utf-8"))
    par_id = {p["id"]: p for p in donnees["packages"]}
    noeuds = {n["id"]: n for n in donnees["resolve"]["nodes"]}
    racine = donnees["resolve"]["root"]
    vus, a_voir = {racine}, [racine]
    while a_voir:
        for dep in noeuds[a_voir.pop()]["deps"]:
            if dep["pkg"] not in vus and any(k["kind"] is None for k in dep["dep_kinds"]):
                vus.add(dep["pkg"])
                a_voir.append(dep["pkg"])
    vus.remove(racine)
    return sorted((par_id[i] for i in vus), key=lambda p: (p["name"], p["version"]))


def fichiers_de_licence(paquet):
    """(chemin dans le paquet, texte), y compris ceux du code tiers qu'il embarque."""
    dossier = Path(paquet["manifest_path"]).parent
    trouves = {
        f.relative_to(dossier).as_posix(): f
        for f in dossier.rglob("*")
        if re.match(r"(?i)(license|licence|copying|notice)", f.name) and f.is_file()
    }
    for nom in AUTRES_TEXTES.get(paquet["name"], ()):
        if not (dossier / nom).is_file():
            arret(f"texte de licence introuvable dans {paquet['name']} : {nom}")
        trouves[nom] = dossier / nom
    return [
        (nom, normaliser(trouves[nom].read_text(encoding="utf-8-sig", errors="replace")))
        for nom in sorted(trouves)
    ]


def produire():
    textes = {}  # texte -> qui l'utilise, dans l'ordre de première apparition
    liste = []
    apache = None

    def ajouter(texte, utilisateur):
        textes.setdefault(texte, []).append(utilisateur)

    dependances = paquets()
    for p in dependances:
        nom = f"{p['name']} {p['version']}"
        licence = p["license"]
        if not licence or not acceptee(licence):
            arret(f"licence non acceptée pour {nom} : {licence}")
        fichiers = fichiers_de_licence(p)
        remarque = "" if fichiers else ", aucun fichier de licence dans le paquet"
        # La licence MIT exige la reproduction de sa mention : jamais sans texte.
        if not fichiers and "MIT" in licence:
            if p["name"] not in TEXTES_ABSENTS:
                arret(f"LICENSE-MIT introuvable pour {nom}")
            fichiers = [("LICENSE-MIT, repris de son dépôt", normaliser(TEXTES_ABSENTS[p["name"]]))]
        liste.append(f"- {nom} ({licence}{remarque})")
        for chemin, texte in fichiers:
            ajouter(texte, f"{nom} ({chemin})")
            if p["name"] == PAQUET_APACHE and chemin == "LICENSE":
                apache = texte
    if apache is None or "Apache License" not in apache:
        arret(f"texte d'Apache-2.0 introuvable dans {PAQUET_APACHE}")

    livres = {p["name"]: p["version"] for p in dependances}
    if livres.get("accesskit") != CHROMIUM_VERSION:
        arret("accesskit a changé de version : revérifie la notice de Chromium")
    chromium = (
        f"accesskit {CHROMIUM_VERSION} (BSD), code venu de Chromium, cité dans "
        f"accesskit-{CHROMIUM_VERSION}/src/lib.rs, lignes 6 à 9"
    )
    ajouter(normaliser(CHROMIUM), chromium)
    if "accesskit_consumer" in livres:
        consommateur = f"accesskit_consumer {livres['accesskit_consumer']}"
        ajouter(normaliser(CHROMIUM), f"{consommateur} (BSD), code venu de Chromium")

    proto = "emulator_controller.proto (Apache-2.0)"
    droits = next(
        (l.lstrip("/ ") for l in PROTO.read_text(encoding="utf-8").splitlines() if "Copyright" in l),
        None,
    )
    if droits is None:
        arret("mention de droits introuvable dans le fichier proto")
    ajouter(apache, proto)
    police = "IBM Plex Sans 3.201 (OFL-1.1), police des fenêtres"
    ajouter(normaliser(POLICE.read_text(encoding="utf-8-sig")), police)
    std = "bibliothèque standard de Rust (MIT OR Apache-2.0), liée à riotdroid.exe et riotdroidw.exe"
    ajouter(normaliser(RUST_MIT), std)
    ajouter(apache, std)
    mingw = "mingw-w64, bibliothèque d'exécution (webcam)"
    gcc = "GCC, libgcc et libstdc++ (webcam) : GPL-3.0 avec exception d'exécution"
    ajouter(normaliser(MINGW), mingw)
    ajouter(normaliser(GCC), gcc)

    blocs = [
        "LICENCES TIERCES DE RIOTDROID",
        "Ce fichier est écrit par tools/licences.py : ne le modifie pas à la main.\n"
        "RiotDroid est sous licence MIT (fichier LICENSE). Ses programmes contiennent\n"
        "aussi les composants ci-dessous, chacun sous sa propre licence.",
        "Bibliothèques Rust liées à riotdroid.exe et riotdroidw.exe\n\n" + "\n".join(liste),
        "Autres composants\n\n"
        f"- {proto}, du projet Android, copié sans modification.\n  {droits}\n"
        f"- {police}\n"
        f"- {std}\n"
        f"- {chromium}\n"
        f"- {mingw}\n"
        f"- {gcc}",
    ]
    for texte, utilisateurs in textes.items():
        entete = "\n".join(f"  {u}" for u in utilisateurs)
        blocs.append(f"{'=' * 78}\nTexte utilisé par :\n{entete}\n{'=' * 78}\n\n{texte}")
    return "\n\n".join(blocs) + "\n"


def main():
    arguments = sys.argv[1:]
    if arguments not in ([], ["--verifier"]):
        arret("usage : python3 tools/licences.py [--verifier]")
    contenu = produire()
    if not arguments:
        SORTIE.write_text(contenu, encoding="utf-8", newline="\n")
        return
    # Lecture en mode texte : les \r\n que Git peut ajouter sous Windows sont ignorés.
    if not SORTIE.is_file() or SORTIE.read_text(encoding="utf-8") != contenu:
        arret("LICENCES-TIERCES.txt n'est pas à jour : relance « python3 tools/licences.py »")


if __name__ == "__main__":
    main()
