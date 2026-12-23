//! Campagne d'essais sans personne devant le PC (`riotdroid banc campagne`) :
//! mesures à froid, recherche du blocage après une reprise, puis applis inutiles.
//! Chaque partie est indépendante : l'échec de l'une n'arrête pas les suivantes.

use crate::bench::{self, Bench, Opening};
use crate::config::Config;
use crate::hibernate;
use crate::instance::{ask_close, instance_path};
use crate::state::{read, state_path, Phase};
use anyhow::{bail, Context};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Comment Android est ouvert pendant un essai.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Sans la fenêtre de RiotDroid.
    Bare,
    /// Avec sa fenêtre, sans webcam.
    Window,
    /// Avec sa fenêtre et la webcam.
    WindowCamera,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::Bare => "sans fenêtre",
            Mode::Window => "avec fenêtre",
            Mode::WindowCamera => "avec fenêtre et caméra",
        }
    }
}

/// Une série : `times` reprises de suite, chacune après `pause`.
#[derive(Clone, Copy, Debug)]
pub struct Series {
    pub mode: Mode,
    pub times: u32,
    pub pause: Duration,
}

const SHORT: Duration = Duration::from_secs(5);
/// Plus longue que celle après laquelle une reprise s'est bloquée.
const LONG: Duration = Duration::from_secs(22 * 60);

/// Du plus parlant au plus long : une campagne écourtée garde le principal.
pub const SERIES: [Series; 5] = [
    Series {
        mode: Mode::Window,
        times: 4,
        pause: SHORT,
    },
    Series {
        mode: Mode::Bare,
        times: 4,
        pause: SHORT,
    },
    Series {
        mode: Mode::WindowCamera,
        times: 3,
        pause: SHORT,
    },
    Series {
        mode: Mode::Bare,
        times: 1,
        pause: LONG,
    },
    Series {
        mode: Mode::Window,
        times: 1,
        pause: LONG,
    },
];

/// Ouverture la plus longue attendue avec la fenêtre : reprise bloquée, puis à froid.
const WINDOW_WAIT: Duration = Duration::from_secs(300);
/// Fermeture la plus longue : enregistrement, puis arrêt.
const CLOSE_WAIT: Duration = Duration::from_secs(150);

/// Une session ouverte, à fermer.
enum Session {
    Bare(Option<Child>),
    Window(Child),
}

/// Ce dont la campagne a besoin.
pub struct Campaign<'a> {
    pub bench: Bench<'a>,
    /// Configuration des vrais comptes : seulement copiée.
    pub real: &'a Config,
    /// Tue l'émulateur et tout ce qu'il a lancé.
    pub kill: &'a dyn Fn(&mut Child),
    pub say: &'a dyn Fn(&str),
    /// Fin de la campagne.
    pub until: Instant,
}

impl Campaign<'_> {
    /// Toute la campagne. `freeze_until` : fin de la recherche du blocage, pour
    /// laisser du temps aux applis.
    pub fn run(&self, freeze_until: Instant) {
        self.part("Mesures à froid", || self.cold());
        self.part("Blocage après une reprise", || self.freeze(freeze_until));
        self.part("Applis inutiles", || self.apps());
    }

    fn part(&self, name: &str, f: impl FnOnce() -> anyhow::Result<()>) {
        (self.say)(&format!("=== {name}"));
        match f() {
            Ok(()) => (self.say)(&format!("=== {name} : terminé")),
            Err(e) => (self.say)(&format!("=== {name} : arrêté. {e:#}")),
        }
    }

    fn cold(&self) -> anyhow::Result<()> {
        let copy = bench::ensure_copy(self.real)?;
        let openings = self.bench.measure(&copy, 5, true, self.say)?;
        self.median("Médiane à froid", &openings);
        Ok(())
    }

    fn median(&self, name: &str, openings: &[Opening]) {
        let of = |f: fn(&Opening) -> Duration| {
            bench::median(openings.iter().map(|o| f(o).as_millis() as u64).collect()).unwrap_or(0)
        };
        (self.say)(&format!(
            "{name} : {} ms, dont Riot Mobile {} ms.",
            of(|o| o.total),
            of(|o| o.app)
        ));
    }

    fn freeze(&self, until: Instant) -> anyhow::Result<()> {
        let copy = bench::ensure_copy(self.real)?;
        for series in SERIES {
            // Départ à froid, reprise et surveillance, avec de la marge.
            let need = series.pause + Duration::from_secs(5 * 60);
            for n in 1..=series.times {
                if Instant::now() + need > until {
                    (self.say)(&format!(
                        "{} : {} reprise(s) sur {}, faute de temps.",
                        series.mode.name(),
                        n - 1,
                        series.times
                    ));
                    break;
                }
                let seen = match self.one(&copy, series, n) {
                    Ok(seen) => seen,
                    Err(e) => format!("essai impossible : {e:#}"),
                };
                (self.say)(&format!(
                    "Reprise {n}/{} {}, pause de {} s : {seen}",
                    series.times,
                    series.mode.name(),
                    series.pause.as_secs()
                ));
            }
            // La série suivante part de sa propre veille.
            hibernate::unseal(&copy);
        }
        Ok(())
    }

    /// Une reprise surveillée une minute. Prépare d'abord la veille s'il n'y en a pas.
    fn one(&self, copy: &Config, series: Series, n: u32) -> anyhow::Result<String> {
        if !hibernate::marked(copy) {
            let session = self.open(copy, series.mode)?;
            (self.bench.sleep)(Duration::from_secs(20));
            if !self.close(copy, session, true) {
                bail!("Android n'a pas pu être mis en veille");
            }
        }
        (self.bench.sleep)(series.pause);
        let begin = Instant::now();
        let session = self.open(copy, series.mode)?;
        let took = begin.elapsed().as_secs();
        // Une reprise ratée a supprimé l'instantané, puis redémarré à froid.
        if !hibernate::kept(copy) {
            self.close(copy, session, false);
            return Ok(format!(
                "BLOQUÉE avant l'ouverture, redémarrée à froid ({took} s)"
            ));
        }
        match self.bench.frozen(copy) {
            None => {
                self.close(copy, session, true);
                Ok(format!("normale ({took} s)"))
            }
            Some(seen) => {
                let log = format!(
                    "banc-fige-{:?}-{}-{n}.log",
                    series.mode,
                    series.pause.as_secs()
                );
                let _ = std::fs::copy(
                    crate::emulator::log_path(copy),
                    self.real.sdk_dir.join(&log),
                );
                self.close(copy, session, false);
                Ok(format!(
                    "FIGÉE après l'ouverture ({took} s) : {seen} [{log}]"
                ))
            }
        }
    }

    fn open(&self, copy: &Config, mode: Mode) -> anyhow::Result<Session> {
        if mode == Mode::Bare {
            let opened = self.bench.open(copy, Duration::from_secs(60))?;
            let mut opened = opened.context("Riot Mobile ne s'est pas ouvert")?;
            return Ok(Session::Bare(opened.child.take()));
        }
        let mut command = Command::new(std::env::current_exe()?);
        command
            .args(["banc", "ouvrir", "--compte", &self.bench.account.name])
            .stdin(Stdio::null());
        if mode == Mode::Window {
            command.arg("--sans-camera");
        }
        let mut child = command.spawn().context("Fenêtre impossible à lancer")?;
        let (state, instance) = (
            state_path().context("Dossier de configuration introuvable")?,
            instance_path().context("Dossier de configuration introuvable")?,
        );
        let deadline = Instant::now() + WINDOW_WAIT;
        loop {
            if let Some(status) = child.try_wait()? {
                bail!("la fenêtre s'est fermée toute seule ({status})");
            }
            if read(&state, &instance).is_some_and(|s| s.phase == Phase::Open) {
                return Ok(Session::Window(child));
            }
            if Instant::now() >= deadline {
                self.end_window(copy, child, &instance, false);
                bail!(
                    "la fenêtre ne s'est pas ouverte en {} s",
                    WINDOW_WAIT.as_secs()
                );
            }
            (self.bench.sleep)(Duration::from_millis(500));
        }
    }

    /// Ferme la session ; vrai si elle peut être reprise. Une session figée n'est
    /// jamais gardée.
    fn close(&self, copy: &Config, session: Session, keep: bool) -> bool {
        match session {
            Session::Bare(child) => self.bench.close(copy, child, keep),
            Session::Window(child) => match instance_path() {
                Some(instance) => self.end_window(copy, child, &instance, keep),
                None => false,
            },
        }
    }

    fn end_window(&self, copy: &Config, mut child: Child, instance: &Path, keep: bool) -> bool {
        let asked = ask_close(instance).is_ok();
        let deadline = Instant::now() + CLOSE_WAIT;
        let mut ended = false;
        while asked && !ended && Instant::now() < deadline {
            ended = !matches!(child.try_wait(), Ok(None));
            if !ended {
                (self.bench.sleep)(Duration::from_millis(500));
            }
        }
        if !ended {
            let _ = crate::emulator::stop(self.bench.r, copy);
            (self.kill)(&mut child);
        }
        if !keep || !ended {
            hibernate::unseal(copy);
        }
        hibernate::marked(copy)
    }

    fn apps(&self) -> anyhow::Result<()> {
        let journal = self.real.sdk_dir.join("banc.csv");
        let found = self.bench.lighten(self.real, &journal, self.say)?;
        (self.say)(&format!(
            "Désactivables ({}) : {}",
            found.useless.len(),
            found.useless.join(", ")
        ));
        (self.say)(&format!(
            "Nécessaires ({}) : {}",
            found.needed.len(),
            found.needed.join(", ")
        ));
        (self.say)(&format!(
            "Riot Mobile s'ouvre sans les services Google : {}.",
            if found.google_needed { "non" } else { "oui" }
        ));
        if Instant::now() + Duration::from_secs(10 * 60) < self.until {
            let copy = bench::ensure_copy(self.real)?;
            let openings = self.bench.measure(&copy, 5, true, self.say)?;
            self.median("Médiane à froid, applis désactivées", &openings);
        }
        Ok(())
    }
}

/// Empêche le PC de se mettre en veille tant que ce programme tourne. L'écran, lui,
/// peut s'éteindre.
pub fn keep_awake() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn SetThreadExecutionState(flags: u32) -> u32;
        }
        const ES_CONTINUOUS: u32 = 0x8000_0000;
        const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
        // SAFETY : la fonction ne reçoit que des drapeaux documentés.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
    }
}
