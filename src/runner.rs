//! Exécution de processus derrière le trait `CommandRunner`, pour tester la
//! logique sans SDK Android ni Windows. Les arguments sont toujours passés un
//! par un (`Command::arg`), jamais en ligne de commande construite en chaîne.

use anyhow::{anyhow, Context};
use std::ffi::{OsStr, OsString};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
}

pub trait CommandRunner {
    /// Lance le programme, attend sa fin et capture stdout/stderr.
    fn run(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &[(&str, &OsStr)],
    ) -> anyhow::Result<Output>;

    /// Comme `run`, mais le programme est tué s'il tourne encore après
    /// `timeout` : `None`. Seule la sortie standard est gardée.
    fn run_within(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &[(&str, &OsStr)],
        _timeout: Duration,
    ) -> anyhow::Result<Option<Output>> {
        self.run(program, args, env).map(Some)
    }

    /// Comme `run`, avec `stdin` écrit sur l'entrée standard du processus.
    fn run_with_stdin(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &[(&str, &OsStr)],
        stdin: &str,
    ) -> anyhow::Result<Output>;

    /// Lance le programme avec stdin/stdout/stderr hérités (l'utilisateur répond
    /// lui-même) et renvoie le code de sortie.
    fn run_interactive(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &[(&str, &OsStr)],
    ) -> anyhow::Result<i32>;

    /// Lance le programme en arrière-plan sans attendre. Si `log` est donné, le
    /// fichier est créé (ou vidé) et reçoit stdout et stderr ; sinon les deux
    /// sont ignorés.
    fn spawn(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &[(&str, &OsStr)],
        log: Option<&Path>,
    ) -> anyhow::Result<Child>;

    /// Lance le programme en arrière-plan, sans console, entrée et sortie
    /// standard redirigées vers l'appelant (stderr ignoré). Fermer son entrée
    /// lui dit de s'arrêter : aucun autre processus n'en hérite.
    fn spawn_piped(&self, program: &Path, _args: &[&OsStr]) -> anyhow::Result<Child> {
        Err(anyhow!("spawn_piped indisponible : {}", program.display()))
    }
}

/// Le même, dont chaque `run` est tué après `limit` : un Android figé peut ne
/// jamais répondre, et l'ouverture d'un compte attendrait sans fin. La sortie
/// d'erreur est alors perdue.
pub struct Bounded<'a> {
    pub inner: &'a dyn CommandRunner,
    pub limit: Duration,
}

impl CommandRunner for Bounded<'_> {
    fn run(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &[(&str, &OsStr)],
    ) -> anyhow::Result<Output> {
        self.inner
            .run_within(program, args, env, self.limit)?
            .ok_or_else(|| anyhow!("Android ne répond plus."))
    }

    fn run_within(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &[(&str, &OsStr)],
        timeout: Duration,
    ) -> anyhow::Result<Option<Output>> {
        self.inner.run_within(program, args, env, timeout)
    }

    fn run_with_stdin(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &[(&str, &OsStr)],
        stdin: &str,
    ) -> anyhow::Result<Output> {
        self.inner.run_with_stdin(program, args, env, stdin)
    }

    fn run_interactive(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &[(&str, &OsStr)],
    ) -> anyhow::Result<i32> {
        self.inner.run_interactive(program, args, env)
    }

    fn spawn(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &[(&str, &OsStr)],
        log: Option<&Path>,
    ) -> anyhow::Result<Child> {
        self.inner.spawn(program, args, env, log)
    }

    fn spawn_piped(&self, program: &Path, args: &[&OsStr]) -> anyhow::Result<Child> {
        self.inner.spawn_piped(program, args)
    }
}

/// Implémentation réelle basée sur `std::process::Command`.
pub struct SystemRunner;

#[cfg(windows)]
fn no_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn no_window(_cmd: &mut Command) {}

fn build(program: &Path, args: &[&OsStr], env: &[(&str, &OsStr)]) -> Command {
    let mut cmd = Command::new(program);
    // Lancé depuis PowerShell 7, RiotDroid en hérite un `PSModulePath` avec
    // lequel Windows PowerShell 5.1 ne charge plus ses modules. Retiré, il
    // reprend le sien.
    if program
        .file_stem()
        .is_some_and(|s| s.eq_ignore_ascii_case("powershell"))
    {
        cmd.env_remove("PSModulePath");
    }
    for a in args {
        cmd.arg(a);
    }
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd
}

fn to_output(o: std::process::Output) -> Output {
    Output {
        status: o.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
    }
}

impl CommandRunner for SystemRunner {
    fn run(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &[(&str, &OsStr)],
    ) -> anyhow::Result<Output> {
        let mut cmd = build(program, args, env);
        no_window(&mut cmd);
        let o = cmd
            .stdin(Stdio::null())
            .output()
            .with_context(|| format!("Impossible de lancer {}", program.display()))?;
        Ok(to_output(o))
    }

    fn run_within(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &[(&str, &OsStr)],
        timeout: Duration,
    ) -> anyhow::Result<Option<Output>> {
        // Un fichier et non un tube : un processus laissé par le programme ne
        // peut pas faire attendre la lecture.
        let mut file = tempfile::tempfile().context("Fichier temporaire impossible à créer")?;
        let mut cmd = build(program, args, env);
        no_window(&mut cmd);
        let mut child = cmd
            .stdin(Stdio::null())
            .stdout(
                file.try_clone()
                    .context("Fichier temporaire inutilisable")?,
            )
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("Impossible de lancer {}", program.display()))?;
        let deadline = Instant::now() + timeout;
        let status = loop {
            if let Some(status) = child
                .try_wait()
                .with_context(|| format!("Échec d'attente de {}", program.display()))?
            {
                break status;
            }
            if Instant::now() >= deadline {
                // Il vient peut-être de finir : rien à signaler alors.
                let _ = child.kill();
                let _ = child.wait();
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let mut stdout = Vec::new();
        file.seek(SeekFrom::Start(0))
            .and_then(|_| file.read_to_end(&mut stdout))
            .context("Fichier temporaire illisible")?;
        Ok(Some(Output {
            status: status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&stdout).into_owned(),
            stderr: String::new(),
        }))
    }

    fn run_with_stdin(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &[(&str, &OsStr)],
        stdin: &str,
    ) -> anyhow::Result<Output> {
        let mut cmd = build(program, args, env);
        no_window(&mut cmd);
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("Impossible de lancer {}", program.display()))?;
        let mut pipe = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("stdin indisponible"))?;
        let data = stdin.as_bytes().to_vec();
        // Écriture dans un fil séparé pour éviter un blocage si le processus
        // remplit sa sortie avant d'avoir lu toute l'entrée.
        let writer = std::thread::spawn(move || {
            let _ = pipe.write_all(&data);
        });
        let o = child
            .wait_with_output()
            .with_context(|| format!("Échec d'attente de {}", program.display()))?;
        let _ = writer.join();
        Ok(to_output(o))
    }

    fn run_interactive(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &[(&str, &OsStr)],
    ) -> anyhow::Result<i32> {
        let status = build(program, args, env)
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .status()
            .with_context(|| format!("Impossible de lancer {}", program.display()))?;
        Ok(status.code().unwrap_or(-1))
    }

    fn spawn(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &[(&str, &OsStr)],
        log: Option<&Path>,
    ) -> anyhow::Result<Child> {
        let mut cmd = build(program, args, env);
        no_window(&mut cmd);
        let (out, err) = match log {
            Some(path) => {
                let file = std::fs::File::create(path)
                    .with_context(|| format!("Impossible de créer {}", path.display()))?;
                let clone = file
                    .try_clone()
                    .with_context(|| format!("Impossible de dupliquer {}", path.display()))?;
                (Stdio::from(file), Stdio::from(clone))
            }
            None => (Stdio::null(), Stdio::null()),
        };
        cmd.stdin(Stdio::null())
            .stdout(out)
            .stderr(err)
            .spawn()
            .with_context(|| format!("Impossible de lancer {}", program.display()))
    }

    fn spawn_piped(&self, program: &Path, args: &[&OsStr]) -> anyhow::Result<Child> {
        let mut cmd = build(program, args, &[]);
        no_window(&mut cmd);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("Impossible de lancer {}", program.display()))
    }
}

struct Expectation {
    program_suffix: String,
    args_contains: Vec<String>,
    out: Output,
}

type Call = (PathBuf, Vec<OsString>);

/// Détails d'un appel `spawn` : fichier journal demandé et environnement transmis.
pub type SpawnInfo = (Option<PathBuf>, Vec<(String, OsString)>);

/// Faux exécuteur pour les tests : réponses programmées, appels enregistrés.
#[derive(Default)]
pub struct FakeRunner {
    expectations: Mutex<Vec<Expectation>>,
    calls: Mutex<Vec<Call>>,
    stdins: Mutex<Vec<String>>,
    spawns: Mutex<Vec<SpawnInfo>>,
    run_envs: Mutex<Vec<Vec<(String, OsString)>>>,
}

impl FakeRunner {
    pub fn new() -> Self {
        Self::default()
    }

    /// Programme une réponse : s'applique à un appel dont le programme se termine
    /// par `program_suffix` (« .exe » final ignoré au besoin : chemin complet sous
    /// Windows) et dont les arguments contiennent tous `args_contains`.
    /// La première attente correspondante est utilisée.
    pub fn expect(&self, program_suffix: &str, args_contains: &[&str], out: Output) {
        self.expectations.lock().unwrap().push(Expectation {
            program_suffix: program_suffix.to_string(),
            args_contains: args_contains.iter().map(|s| s.to_string()).collect(),
            out,
        });
    }

    /// Appels reçus, dans l'ordre (programme, arguments).
    pub fn calls(&self) -> Vec<(PathBuf, Vec<OsString>)> {
        self.calls.lock().unwrap().clone()
    }

    /// Entrées standard transmises via `run_with_stdin`, dans l'ordre.
    pub fn stdin_calls(&self) -> Vec<String> {
        self.stdins.lock().unwrap().clone()
    }

    /// Environnement reçu par chaque `run`, dans l'ordre.
    pub fn run_envs(&self) -> Vec<Vec<(String, OsString)>> {
        self.run_envs.lock().unwrap().clone()
    }

    /// Journal et environnement reçus par chaque `spawn`, dans l'ordre.
    pub fn spawn_infos(&self) -> Vec<SpawnInfo> {
        self.spawns.lock().unwrap().clone()
    }

    fn record_and_match(&self, program: &Path, args: &[&OsStr]) -> anyhow::Result<Output> {
        self.calls.lock().unwrap().push((
            program.to_path_buf(),
            args.iter().map(|a| a.to_os_string()).collect(),
        ));
        let prog = program.to_string_lossy();
        let lossy: Vec<String> = args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let exps = self.expectations.lock().unwrap();
        exps.iter()
            .find(|e| {
                (prog.ends_with(&e.program_suffix)
                    || prog
                        .strip_suffix(".exe")
                        .is_some_and(|p| p.ends_with(&e.program_suffix)))
                    && e.args_contains.iter().all(|c| lossy.iter().any(|a| a == c))
            })
            .map(|e| e.out.clone())
            .ok_or_else(|| anyhow!("Appel non programmé : {} {:?}", prog, lossy))
    }
}

impl CommandRunner for FakeRunner {
    fn run(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &[(&str, &OsStr)],
    ) -> anyhow::Result<Output> {
        self.run_envs.lock().unwrap().push(
            env.iter()
                .map(|(k, v)| (k.to_string(), v.to_os_string()))
                .collect(),
        );
        self.record_and_match(program, args)
    }

    fn run_with_stdin(
        &self,
        program: &Path,
        args: &[&OsStr],
        _env: &[(&str, &OsStr)],
        stdin: &str,
    ) -> anyhow::Result<Output> {
        self.stdins.lock().unwrap().push(stdin.to_string());
        self.record_and_match(program, args)
    }

    fn run_interactive(
        &self,
        program: &Path,
        args: &[&OsStr],
        _env: &[(&str, &OsStr)],
    ) -> anyhow::Result<i32> {
        Ok(self.record_and_match(program, args)?.status)
    }

    fn spawn(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &[(&str, &OsStr)],
        log: Option<&Path>,
    ) -> anyhow::Result<Child> {
        self.spawns.lock().unwrap().push((
            log.map(Path::to_path_buf),
            env.iter()
                .map(|(k, v)| (k.to_string(), v.to_os_string()))
                .collect(),
        ));
        self.record_and_match(program, args)?;
        Err(anyhow!(
            "FakeRunner ne peut pas créer de vrai processus (spawn)"
        ))
    }

    fn spawn_piped(&self, program: &Path, args: &[&OsStr]) -> anyhow::Result<Child> {
        self.record_and_match(program, args)?;
        Err(anyhow!(
            "FakeRunner ne peut pas créer de vrai processus (spawn_piped)"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Vrai si la commande construite retire `PSModulePath` de l'environnement.
    fn drops_module_path(program: &Path) -> bool {
        build(program, &[], &[])
            .get_envs()
            .any(|(k, v)| k == "PSModulePath" && v.is_none())
    }

    #[test]
    fn windows_powershell_does_not_inherit_the_module_path() {
        assert!(drops_module_path(Path::new("powershell")));
        let full = Path::new("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("PowerShell.exe");
        assert!(drops_module_path(&full));
        assert!(!drops_module_path(Path::new("pwsh")));
        assert!(!drops_module_path(Path::new("adb.exe")));
    }
}
