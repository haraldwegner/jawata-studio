//! The folder a test's stand-in home is built in: one that is NOT under the guard's scratch roots.
//!
//! The guard allows the platform temp folder and, on unix, `/tmp` as scratch (`workspace_roots()` in `src/local.rs`), so a home built
//! under either would let every refusal case through. `CARGO_TARGET_TMPDIR` is under `/tmp` whenever the checkout is, so this falls
//! back to `/var/tmp`, and panics when neither lies outside those roots.
//!
//! Included by each test crate that needs it with `#[path = "support/scratch_root.rs"] mod scratch_root;`.

use std::path::{Path, PathBuf};

/// The canonical form of `path`; the path unchanged when canonicalisation fails.
fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Whether the canonical form of `path` lies under any of the guard's scratch roots.
fn under_a_scratch_root(path: &Path, roots: &[PathBuf]) -> bool {
    let canon = canonical(path);
    roots.iter().any(|root| canon.starts_with(root))
}

/// A folder that is not under the platform temp folder nor, on unix, under `/tmp`, for a stand-in home.
pub fn scratch_root() -> PathBuf {
    let mut roots = vec![canonical(&std::env::temp_dir())];
    if cfg!(unix) {
        roots.push(canonical(Path::new("/tmp")));
    }
    let target_tmp = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    if !under_a_scratch_root(&target_tmp, &roots) {
        return target_tmp;
    }
    if cfg!(unix) {
        let var_tmp = PathBuf::from("/var/tmp");
        if var_tmp.exists() && !under_a_scratch_root(&var_tmp, &roots) {
            return var_tmp;
        }
    }
    panic!(
        "no folder outside the guard's scratch roots (the platform temp folder and /tmp) to build a stand-in home in; run these tests from a checkout outside them"
    );
}
