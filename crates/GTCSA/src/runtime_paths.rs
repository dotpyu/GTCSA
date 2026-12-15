//! Runtime asset-root resolution (v0.2.4 Workstream W0-1).
//!
//! Release packaging ships `GTCSA` and `assets/` side by side in `dist/`, so
//! every compile-time `CARGO_MANIFEST_DIR` join is wrong on a player machine.
//! One resolver owns the decision instead, with this precedence:
//!
//! 1. `--asset-root <dir>` CLI flag,
//! 2. `GTCSA_ASSET_ROOT` environment variable,
//! 3. `<exe_dir>/assets`,
//! 4. `<exe_dir>/../assets`,
//! 5. `<cwd>/assets`,
//! 6. `CARGO_MANIFEST_DIR/../..` (development fallback only, logged).
//!
//! A candidate is either the bundle root that contains `assets/` or the
//! `assets/` directory itself; both normalize to the canonical bundle root.
//! [`RuntimePaths::global`] caches the discovery in a [`OnceLock`] and logs the
//! chosen canonical directory exactly once.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Directory name every resolved asset path is relative to.
pub const ASSETS_DIR: &str = "assets";
/// CLI flag selecting the bundle root explicitly.
pub const ASSET_ROOT_FLAG: &str = "--asset-root";
/// Environment variable selecting the bundle root explicitly.
pub const ASSET_ROOT_ENV: &str = "GTCSA_ASSET_ROOT";

static GLOBAL: OnceLock<RuntimePaths> = OnceLock::new();

/// Which precedence rule selected the bundle root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RootSource {
    /// `--asset-root <dir>`.
    Flag,
    /// `GTCSA_ASSET_ROOT`.
    Env,
    /// `<exe_dir>/assets`.
    ExeAssets,
    /// `<exe_dir>/../assets`.
    ExeParentAssets,
    /// `<cwd>/assets`.
    CwdAssets,
    /// `CARGO_MANIFEST_DIR/../..` — development checkouts only.
    DevFallback,
}

impl RootSource {
    /// Stable label used by the startup log line.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Flag => "flag",
            Self::Env => "env",
            Self::ExeAssets => "exe/assets",
            Self::ExeParentAssets => "exe/../assets",
            Self::CwdAssets => "cwd/assets",
            Self::DevFallback => "dev-fallback",
        }
    }
}

/// Resolved bundle root plus the asset requests that did not resolve.
pub struct RuntimePaths {
    root: PathBuf,
    source: RootSource,
    missing: Mutex<Vec<String>>,
}

impl RuntimePaths {
    /// The process-wide resolver, discovered once from the CLI and environment.
    ///
    /// The first call also prints the single `[assets] root=...` startup line.
    pub fn global() -> &'static RuntimePaths {
        GLOBAL.get_or_init(|| {
            let paths = RuntimePaths::discover(cli_asset_root(), env_asset_root());
            println!(
                "[assets] root={} source={}",
                paths.root().display(),
                paths.source().label()
            );
            if paths.source == RootSource::DevFallback {
                println!(
                    "[assets] WARN development fallback root; packaged builds must ship assets/ next to the executable (set --asset-root or {ASSET_ROOT_ENV})"
                );
            }
            paths
        })
    }

    /// Resolves the roots in precedence order.
    pub fn discover(cli: Option<PathBuf>, env: Option<PathBuf>) -> Self {
        if let Some(dir) = cli {
            if let Some(root) = bundle_root(&dir) {
                return Self::new(root, RootSource::Flag);
            }
            eprintln!(
                "[assets] WARN {ASSET_ROOT_FLAG} '{}' has no {ASSETS_DIR}/ folder; ignoring",
                dir.display()
            );
        }
        if let Some(dir) = env {
            if let Some(root) = bundle_root(&dir) {
                return Self::new(root, RootSource::Env);
            }
            eprintln!(
                "[assets] WARN {ASSET_ROOT_ENV} '{}' has no {ASSETS_DIR}/ folder; ignoring",
                dir.display()
            );
        }
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf));
        if let Some(dir) = &exe_dir {
            if let Some(root) = bundle_root(dir) {
                return Self::new(root, RootSource::ExeAssets);
            }
        }
        if let Some(dir) = exe_dir.as_deref().and_then(Path::parent) {
            if let Some(root) = bundle_root(dir) {
                return Self::new(root, RootSource::ExeParentAssets);
            }
        }
        if let Ok(cwd) = std::env::current_dir() {
            if let Some(root) = bundle_root(&cwd) {
                return Self::new(root, RootSource::CwdAssets);
            }
        }
        Self::new(
            absolute(&dev_root()).unwrap_or_else(dev_root),
            RootSource::DevFallback,
        )
    }

    /// Canonical bundle root: the directory containing `assets/`.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Which precedence rule won.
    pub fn source(&self) -> RootSource {
        self.source
    }

    /// Resolves a bundle-relative asset path (`assets/...`) against the root.
    ///
    /// Returns `None` and records the request when nothing exists at that path,
    /// so a preflight can report every absent asset. Absolute paths are probed
    /// as given.
    pub fn resolve(&self, relative: impl AsRef<Path>) -> Option<PathBuf> {
        let relative = relative.as_ref();
        let candidate = if relative.is_absolute() {
            relative.to_path_buf()
        } else {
            self.root.join(relative)
        };
        if candidate.exists() {
            return Some(candidate);
        }
        let mut missing = self.missing.lock().unwrap_or_else(|e| e.into_inner());
        let key = relative.to_string_lossy().into_owned();
        if !missing.contains(&key) {
            missing.push(key);
        }
        None
    }

    /// Like [`RuntimePaths::resolve`] but always yields a path.
    ///
    /// Unresolved inputs fall back to the bundle root so the caller's loader
    /// reports a canonical, actionable path instead of a silent cwd-relative miss.
    pub fn resolve_or(&self, path: impl AsRef<Path>) -> PathBuf {
        let path = path.as_ref();
        if path.is_absolute() {
            return path.to_path_buf();
        }
        self.resolve(path).unwrap_or_else(|| self.root.join(path))
    }

    /// Every bundle-relative request that failed to resolve, in request order.
    #[allow(dead_code)] // consumed by the A2 asset preflight
    pub fn missing(&self) -> Vec<String> {
        self.missing
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn new(root: PathBuf, source: RootSource) -> Self {
        Self {
            root,
            source,
            missing: Mutex::new(Vec::new()),
        }
    }
}

/// Resolves an asset path through [`RuntimePaths::global`].
pub fn asset_path(path: impl AsRef<Path>) -> PathBuf {
    RuntimePaths::global().resolve_or(path)
}

/// Development checkout root baked in at compile time; fallback rule only.
pub fn dev_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Accepts a bundle root (`dir/assets`) or the assets directory itself and
/// returns the canonical bundle root.
fn bundle_root(candidate: &Path) -> Option<PathBuf> {
    let candidate = absolute(candidate)?;
    if candidate.join(ASSETS_DIR).is_dir() {
        return Some(candidate);
    }
    if candidate.file_name().is_some_and(|name| name == ASSETS_DIR) && candidate.is_dir() {
        return Some(candidate.parent()?.to_path_buf());
    }
    None
}

/// Makes `candidate` absolute and normalizes `.`/`..` when it exists.
fn absolute(candidate: &Path) -> Option<PathBuf> {
    let joined = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(candidate)
    };
    Some(std::fs::canonicalize(&joined).unwrap_or(joined))
}

/// `--asset-root <dir>` (or `--asset-root=<dir>`) from the process arguments.
fn cli_asset_root() -> Option<PathBuf> {
    cli_asset_root_from(std::env::args_os().skip(1))
}

fn cli_asset_root_from<I: IntoIterator<Item = std::ffi::OsString>>(args: I) -> Option<PathBuf> {
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == ASSET_ROOT_FLAG {
            return args.next().map(PathBuf::from);
        }
        if let Some(value) = arg.to_string_lossy().strip_prefix("--asset-root=") {
            return Some(PathBuf::from(value));
        }
    }
    None
}

/// `GTCSA_ASSET_ROOT` once normalized, ignored when empty.
fn env_asset_root() -> Option<PathBuf> {
    std::env::var_os(ASSET_ROOT_ENV)
        .map(PathBuf::from)
        .filter(|dir| !dir.as_os_str().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a throwaway `dist/{GTCSA,assets}` layout and returns its root.
    struct DistLayout {
        root: PathBuf,
    }

    impl DistLayout {
        /// Copies the 8 small attachment GLBs into a fresh `dist/assets` tree.
        fn new(tag: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "gtcsa_w0_{}_{}_{}",
                tag,
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            ));
            let attachments = root.join("assets/characters/attachments");
            std::fs::create_dir_all(&attachments).expect("create dist assets");
            // The executable placeholder proves the layout is `GTCSA + assets/`.
            std::fs::write(root.join("GTCSA"), b"placeholder").expect("write exe placeholder");
            let source = dev_root().join("assets/characters/attachments");
            let mut copied = 0usize;
            for entry in std::fs::read_dir(&source).expect("read attachments") {
                let entry = entry.expect("dir entry");
                let path = entry.path();
                if path.extension().is_some_and(|ext| ext == "glb") {
                    std::fs::copy(&path, attachments.join(entry.file_name()))
                        .expect("copy attachment glb");
                    copied += 1;
                }
            }
            assert!(copied > 0, "the repo tree must ship attachment GLBs");
            Self { root }
        }
    }

    impl Drop for DistLayout {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn packaged_dist_loads_through_asset_root_without_the_dev_tree() {
        let dist = DistLayout::new("packaged");
        let paths = RuntimePaths::discover(Some(dist.root.clone()), None);
        assert_eq!(paths.source(), RootSource::Flag);
        let expected_root = std::fs::canonicalize(&dist.root).expect("canonical dist root");
        assert_eq!(paths.root(), expected_root);

        let glb = paths
            .resolve("assets/characters/attachments/baseball_cap.glb")
            .expect("baseball_cap.glb resolves inside dist");
        assert!(glb.starts_with(&expected_root), "{}", glb.display());
        assert!(
            !glb.starts_with(std::fs::canonicalize(dev_root()).expect("canonical dev root")),
            "resolver must not reach into the development tree"
        );
        let (doc, _buffers, _images) = gltf::import(&glb).expect("packaged attachment GLB parses");
        assert_eq!(doc.meshes().count(), 1, "one draw-call attachment mesh");

        // An asset that only exists in the checkout must stay unresolved: the
        // dev fallback is never consulted once an explicit root is chosen.
        assert!(paths.resolve("assets/characters/sul_rigged.glb").is_none());
        assert_eq!(
            paths.missing(),
            vec!["assets/characters/sul_rigged.glb".to_string()]
        );
        assert_eq!(
            paths.resolve_or("assets/characters/sul_rigged.glb"),
            expected_root.join("assets/characters/sul_rigged.glb")
        );
    }

    #[test]
    fn assets_directory_also_normalizes_to_the_bundle_root() {
        let dist = DistLayout::new("assetsdir");
        let from_assets = RuntimePaths::discover(Some(dist.root.join("assets")), None);
        let from_root = RuntimePaths::discover(Some(dist.root.clone()), None);
        assert_eq!(from_assets.source(), RootSource::Flag);
        assert_eq!(from_assets.root(), from_root.root());
    }

    #[test]
    fn flag_outranks_the_environment_and_bad_candidates_fall_through() {
        let flag = DistLayout::new("flag");
        let env = DistLayout::new("env");
        let flag_root = std::fs::canonicalize(&flag.root).expect("canonical flag root");
        let env_root = std::fs::canonicalize(&env.root).expect("canonical env root");
        let both = RuntimePaths::discover(Some(flag.root.clone()), Some(env.root.clone()));
        assert_eq!(both.source(), RootSource::Flag);
        assert_eq!(both.root(), flag_root);

        let env_only = RuntimePaths::discover(None, Some(env.root.clone()));
        assert_eq!(env_only.source(), RootSource::Env);
        assert_eq!(env_only.root(), env_root);

        let bad = std::env::temp_dir().join("gtcsa_w0_missing_root");
        let rejected_flag = RuntimePaths::discover(Some(bad.clone()), Some(env.root.clone()));
        assert_eq!(rejected_flag.source(), RootSource::Env);
        let rejected_env = RuntimePaths::discover(None, Some(bad));
        assert_ne!(rejected_env.source(), RootSource::Env);
    }

    #[test]
    fn missing_reports_only_unresolved_requests() {
        let dist = DistLayout::new("missing");
        let paths = RuntimePaths::discover(Some(dist.root.clone()), None);
        assert!(paths.missing().is_empty());
        assert!(
            paths
                .resolve("assets/characters/attachments/baseball_cap.glb")
                .is_some()
        );
        assert!(paths.missing().is_empty());
        assert!(paths.resolve("assets/characters/nope.glb").is_none());
        assert!(paths.resolve("assets/characters/nope.glb").is_none());
        assert_eq!(
            paths.missing(),
            vec!["assets/characters/nope.glb".to_string()]
        );
    }

    #[test]
    fn cli_flag_parses_space_and_equals_forms() {
        let space = ["--gta", "--asset-root", "dist"].map(std::ffi::OsString::from);
        assert_eq!(cli_asset_root_from(space), Some(PathBuf::from("dist")));
        let equals = ["--gta", "--asset-root=dist/"].map(std::ffi::OsString::from);
        assert_eq!(cli_asset_root_from(equals), Some(PathBuf::from("dist/")));
        let absent = ["--gta", "--quality", "performance"].map(std::ffi::OsString::from);
        assert_eq!(cli_asset_root_from(absent), None);
        let dangling = [ASSET_ROOT_FLAG].map(std::ffi::OsString::from);
        assert_eq!(cli_asset_root_from(dangling), None);
    }

    #[test]
    fn global_resolves_the_checkout_tree() {
        let paths = RuntimePaths::global();
        assert!(paths.root().is_dir(), "{}", paths.root().display());
        assert!(paths.root().join(ASSETS_DIR).is_dir());
        assert!(
            paths.resolve("assets/characters/sul_rigged.glb").is_some(),
            "global resolver root: {}",
            paths.root().display()
        );
    }
}
