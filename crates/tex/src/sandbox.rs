//! Runs helper programs (pdfTeX, BibTeX, pandoc) on text the server does not trust.
//!
//! A program is started directly, never through a shell, with a cleared environment and hard limits on time,
//! memory and output. On Linux the kernel also confines it (Landlock): it can read the system's program and
//! TeX trees, read and write its own work directory, and open no other file. From Linux 6.7 it cannot open a
//! network connection either. That is what keeps a document from pulling the server's own files into its
//! output; TeX's `openin_any` setting alone does not cover every primitive.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

/// The file in the work directory that collects what the programs print.
pub const CONSOLE: &str = "console.txt";
/// The largest file a program may write, and so the largest [`read_output`] ever has to read.
pub const MAX_FILE_BYTES: u64 = 32 << 20;
const MAX_DIR_BYTES: u64 = 128 << 20;
/// A build leaves a few dozen files; far more means something is filling the directory.
const MAX_DIR_ENTRIES: usize = 4096;
const MAX_MEMORY_BYTES: u64 = 2 << 30;
const WATCH_EVERY: Duration = Duration::from_millis(250);

/// Where programs, libraries, fonts and TeX packages live. Confined programs may read these, so nothing the
/// server stores may be kept beneath them. Whole trees such as `/usr` are not listed: a settings file under
/// `/usr/local/etc` should stay out of a document's reach.
const READABLE: [&str; 22] = [
    "/usr/bin",
    "/usr/sbin",
    "/usr/lib",
    "/usr/lib32",
    "/usr/lib64",
    "/usr/libexec",
    "/usr/share",
    "/usr/local/bin",
    "/usr/local/lib",
    "/usr/local/share",
    "/usr/local/texlive",
    "/lib",
    "/lib64",
    "/bin",
    "/sbin",
    "/etc/texmf",
    "/etc/fonts",
    "/etc/ld.so.cache",
    "/etc/alternatives",
    "/var/lib/texmf",
    "/opt/texlive",
    "/nix/store",
];
#[cfg(target_os = "linux")]
const DEVICES: [&str; 3] = ["/dev/null", "/dev/zero", "/dev/urandom"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sandbox {
    confined: bool,
}

impl Sandbox {
    /// `None` when the kernel cannot confine programs and running them unconfined was not allowed.
    pub fn detect(allow_unconfined: bool) -> Option<Self> {
        let confined = confine::available();
        (confined || allow_unconfined).then_some(Self { confined })
    }

    pub fn confined(self) -> bool {
        self.confined
    }

    /// Whether confined programs are also cut off from the network, which needs a newer kernel than
    /// confinement of files does.
    pub fn blocks_network(self) -> bool {
        self.confined && confine::blocks_network()
    }

    /// Whether a confined program could read `path`, which must therefore hold nothing private.
    pub fn exposes(path: &Path) -> bool {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_owned());
        READABLE.iter().any(|root| path.starts_with(root))
    }

    /// Runs one program in `dir` to its end and returns its exit code. `Ok(None)` means it was stopped for
    /// running longer than `timeout` or for filling the directory.
    pub async fn run(
        self,
        dir: &Path,
        argv: &[&str],
        env: &[(&str, &str)],
        timeout: Duration,
    ) -> Result<Option<i32>, String> {
        let console = std::fs::File::options()
            .create(true)
            .append(true)
            .open(dir.join(CONSOLE))
            .map_err(|e| format!("could not open the console log: {e}"))?;
        let console_err = console.try_clone().map_err(|e| e.to_string())?;
        let mut cmd = Command::new(argv[0]);
        cmd.args(&argv[1..])
            .current_dir(dir)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", dir)
            .env("TMPDIR", dir)
            .envs(env.iter().copied())
            .stdin(Stdio::null())
            .stdout(console)
            .stderr(console_err)
            .kill_on_drop(true);
        // Held until the child has started: the child applies the ruleset to itself by this descriptor.
        let _ruleset = if self.confined { Some(confine::apply(&mut cmd, dir)?) } else { None };
        limit(&mut cmd, timeout);

        let mut child = cmd.spawn().map_err(|e| format!("could not start {}: {e}", argv[0]))?;
        let pid = child.id();
        let deadline = tokio::time::sleep(timeout);
        tokio::pin!(deadline);
        let mut watch = tokio::time::interval(WATCH_EVERY);
        let status = loop {
            tokio::select! {
                status = child.wait() => break Some(status.map_err(|e| e.to_string())?),
                () = &mut deadline => break None,
                _ = watch.tick() => {
                    let dir = dir.to_owned();
                    if tokio::task::spawn_blocking(move || is_overfull(&dir)).await.unwrap_or(false) {
                        break None;
                    }
                }
            }
        };
        if status.is_none() {
            #[cfg(unix)]
            if let Some(pid) = pid {
                // SAFETY: signals the process group that `limit` made the child the leader of.
                unsafe { libc::killpg(pid as libc::pid_t, libc::SIGKILL) };
            }
            let _ = child.kill().await;
        }
        Ok(status.map(|s| s.code().unwrap_or(-1)))
    }
}

fn is_overfull(dir: &Path) -> bool {
    let (bytes, entries) = usage(dir);
    bytes > MAX_DIR_BYTES || entries > MAX_DIR_ENTRIES
}

/// The bytes and the number of entries in `dir`, folders within it included. Links are not followed.
fn usage(dir: &Path) -> (u64, usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return (0, 0) };
    entries.flatten().filter_map(|e| Some((e.metadata().ok()?, e.path()))).fold(
        (0, 0),
        |(bytes, count), (meta, path)| {
            let (inner_bytes, inner_count) = if meta.is_dir() { usage(&path) } else { (meta.len(), 0) };
            (bytes + inner_bytes, count + inner_count + 1)
        },
    )
}

/// Reads a file that a program left in its work directory, if it is a plain file of at most `max` bytes.
/// A link is refused, so a program cannot hand the server a file from somewhere else.
pub async fn read_output(dir: &Path, name: &str, max: u64) -> std::io::Result<Vec<u8>> {
    let path = dir.join(name);
    let read = move || {
        let mut options = std::fs::File::options();
        options.read(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NOFOLLOW);
        let mut file = options.open(path)?;
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        if meta.len() > max {
            return Err(std::io::ErrorKind::FileTooLarge.into());
        }
        let mut bytes = Vec::with_capacity(meta.len() as usize);
        std::io::Read::read_to_end(&mut file, &mut bytes)?;
        Ok(bytes)
    };
    tokio::task::spawn_blocking(read).await.map_err(std::io::Error::other)?
}

/// Puts the program in its own process group and caps what it may use.
#[cfg(unix)]
fn limit(cmd: &mut Command, timeout: Duration) {
    let limits = [
        (libc::RLIMIT_FSIZE, MAX_FILE_BYTES),
        (libc::RLIMIT_CPU, timeout.as_secs() + 5),
        (libc::RLIMIT_AS, MAX_MEMORY_BYTES),
        (libc::RLIMIT_CORE, 0),
    ];
    cmd.process_group(0);
    // SAFETY: setrlimit is async-signal-safe and the closure touches no shared state.
    unsafe {
        cmd.pre_exec(move || {
            for (resource, limit) in limits {
                let rl = libc::rlimit { rlim_cur: limit, rlim_max: limit };
                if libc::setrlimit(resource, &rl) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
}

#[cfg(not(unix))]
fn limit(_: &mut Command, _: Duration) {}

#[cfg(target_os = "linux")]
mod confine {
    use std::os::fd::{AsRawFd, OwnedFd};
    use std::path::Path;

    use landlock::{
        ABI, Access, AccessFs, AccessNet, CompatLevel, Compatible, Ruleset, RulesetAttr, RulesetCreatedAttr,
        RulesetError, Scope, path_beneath_rules,
    };
    use tokio::process::Command;

    use super::{DEVICES, READABLE};

    const NEWEST: ABI = ABI::V7;

    /// File rules are required. Network and signal rules are added where the kernel has them.
    fn ruleset(dir: &Path) -> Result<OwnedFd, RulesetError> {
        let created = Ruleset::default()
            .set_compatibility(CompatLevel::HardRequirement)
            .handle_access(AccessFs::from_all(ABI::V1))?
            .set_compatibility(CompatLevel::BestEffort)
            .handle_access(AccessFs::from_all(NEWEST))?
            .handle_access(AccessNet::from_all(NEWEST))?
            .scope(Scope::from_all(NEWEST))?
            .create()?
            .add_rules(path_beneath_rules(READABLE, AccessFs::from_read(NEWEST)))?
            .add_rules(path_beneath_rules(DEVICES, AccessFs::ReadFile | AccessFs::WriteFile))?
            .add_rules(path_beneath_rules([dir], AccessFs::from_all(NEWEST)))?;
        let fd: Option<OwnedFd> = created.into();
        Ok(fd.expect("a ruleset with a hard requirement has a descriptor"))
    }

    pub fn available() -> bool {
        ruleset(Path::new("/")).is_ok()
    }

    pub fn blocks_network() -> bool {
        let network = Ruleset::default()
            .set_compatibility(CompatLevel::HardRequirement)
            .handle_access(AccessNet::from_all(NEWEST));
        network.and_then(|ruleset| ruleset.create()).is_ok()
    }

    /// Makes the program confine itself to `dir` and the system trees just before it starts.
    pub fn apply(cmd: &mut Command, dir: &Path) -> Result<OwnedFd, String> {
        let ruleset = ruleset(dir).map_err(|e| format!("could not confine the program: {e}"))?;
        let fd = ruleset.as_raw_fd();
        // SAFETY: two raw system calls on a descriptor the child inherits; nothing is allocated or shared.
        unsafe {
            cmd.pre_exec(move || {
                if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0
                    || libc::syscall(libc::SYS_landlock_restrict_self, fd, 0) != 0
                {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        Ok(ruleset)
    }
}

#[cfg(not(target_os = "linux"))]
mod confine {
    use std::path::Path;

    use tokio::process::Command;

    pub fn available() -> bool {
        false
    }

    pub fn blocks_network() -> bool {
        false
    }

    pub fn apply(_: &mut Command, _: &Path) -> Result<(), String> {
        Err("this system cannot confine programs".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIMEOUT: Duration = Duration::from_secs(20);

    async fn sh(sandbox: Sandbox, dir: &Path, script: &str) -> (Option<i32>, String) {
        let code = sandbox.run(dir, &["sh", "-c", script], &[], TIMEOUT).await.unwrap();
        (code, std::fs::read_to_string(dir.join(CONSOLE)).unwrap_or_default())
    }

    #[tokio::test]
    async fn a_confined_program_reaches_only_its_directory_and_the_system_trees() {
        let Some(sandbox) = Sandbox::detect(false) else {
            eprintln!("skipped: this kernel cannot confine programs");
            return;
        };
        let outside = tempfile::tempdir().unwrap();
        let secret = outside.path().join("secret.txt");
        std::fs::write(&secret, "TOP-SECRET").unwrap();
        let dir = tempfile::tempdir().unwrap();

        let (code, console) = sh(sandbox, dir.path(), &format!("cat {}", secret.display())).await;
        assert!(code != Some(0) && !console.contains("TOP-SECRET"), "{console}");
        let (code, _) = sh(sandbox, dir.path(), &format!("echo x > {}", outside.path().join("new").display())).await;
        assert!(code != Some(0) && !outside.path().join("new").exists());
        let (code, _) = sh(sandbox, dir.path(), "cat /proc/1/environ /etc/passwd").await;
        assert_ne!(code, Some(0), "the server's environment and account list are out of reach");

        let (code, console) =
            sh(sandbox, dir.path(), "echo inside > note.txt && cat note.txt && ls /usr/bin > /dev/null").await;
        assert_eq!(code, Some(0), "{console}");
        assert!(console.contains("inside"));
        assert!(Sandbox::exposes(Path::new("/usr/local/share/fonts")) && !Sandbox::exposes(outside.path()));
        assert!(!Sandbox::exposes(Path::new("/usr/local/etc")) && !Sandbox::exposes(Path::new("/etc")));
        let listed =
            "for d in /usr/local/etc /etc /root /home /tmp /; do ls $d > /dev/null 2>&1 && exit 0; done; exit 1";
        let (code, _) = sh(sandbox, dir.path(), listed).await;
        assert_eq!(code, Some(1), "folders that may hold settings or other people's files cannot even be listed");
    }

    #[tokio::test]
    async fn the_environment_is_cleared_and_limits_hold() {
        let sandbox = Sandbox::detect(true).unwrap();
        // SAFETY: no other thread of this test binary reads this variable.
        unsafe { std::env::set_var("SANDBOX_TEST_SECRET", "LEAKED") };
        let dir = tempfile::tempdir().unwrap();
        let (code, console) = sh(sandbox, dir.path(), "env").await;
        assert_eq!(code, Some(0));
        assert!(!console.contains("LEAKED") && console.contains("HOME="), "{console}");

        let stopped = sandbox.run(dir.path(), &["sleep", "30"], &[], Duration::from_millis(300)).await.unwrap();
        assert_eq!(stopped, None, "a program that runs too long is stopped");
        let (code, _) = sh(sandbox, dir.path(), "head -c 100000000 /dev/zero > big").await;
        assert_ne!(code, Some(0), "one file cannot grow past the limit");
        assert!(std::fs::metadata(dir.path().join("big")).unwrap().len() <= MAX_FILE_BYTES);
    }

    #[tokio::test]
    async fn a_program_that_fills_its_directory_is_stopped() {
        let sandbox = Sandbox::detect(true).unwrap();
        let big = "mkdir deep; i=0; while [ $i -lt 20 ]; do head -c 30000000 /dev/zero > deep/f$i; i=$((i+1)); done";
        let many = "i=0; while [ $i -lt 6000 ]; do : > e$i; i=$((i+1)); done";
        for fill in [big, many] {
            let dir = tempfile::tempdir().unwrap();
            let started = std::time::Instant::now();
            let script = format!("{fill}; sleep 30");
            assert_eq!(sandbox.run(dir.path(), &["sh", "-c", &script], &[], TIMEOUT).await.unwrap(), None, "{fill}");
            assert!(started.elapsed() < Duration::from_secs(15));
        }
    }

    #[tokio::test]
    async fn a_confined_program_cannot_open_a_connection() {
        let Some(sandbox) = Sandbox::detect(false).filter(|sandbox| sandbox.blocks_network()) else {
            eprintln!("skipped: this kernel cannot cut programs off from the network");
            return;
        };
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let dial = format!("echo hello > /dev/tcp/127.0.0.1/{}", listener.local_addr().unwrap().port());
        let confined = sandbox.run(dir.path(), &["bash", "-c", &dial], &[], TIMEOUT).await.unwrap();
        assert_ne!(confined, Some(0));
        assert!(listener.accept().is_err(), "nothing reached the listener");

        let free = Sandbox { confined: false };
        assert_eq!(free.run(dir.path(), &["bash", "-c", &dial], &[], TIMEOUT).await.unwrap(), Some(0));
        assert!(listener.accept().is_ok(), "the same program connects when it is not confined");
    }

    #[tokio::test]
    async fn only_plain_files_of_a_bounded_size_are_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.txt"), "TOP-SECRET").unwrap();
        std::fs::write(dir.path().join("out.txt"), "result").unwrap();
        std::os::unix::fs::symlink(outside.path().join("secret.txt"), dir.path().join("link.txt")).unwrap();

        assert_eq!(read_output(dir.path(), "out.txt", 6).await.unwrap(), b"result");
        let too_large = read_output(dir.path(), "out.txt", 5).await.unwrap_err();
        assert_eq!(too_large.kind(), std::io::ErrorKind::FileTooLarge);
        assert!(read_output(dir.path(), "link.txt", 100).await.is_err(), "a link out of the directory is not followed");
        assert!(read_output(dir.path(), "missing.txt", 100).await.is_err());
    }
}
