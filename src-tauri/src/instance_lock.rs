//! The lock that makes a second start of the studio build nothing (7d-arch-4a). An exclusive advisory lock on `studio-instance.lock`
//! in the state folder, taken before any store, service or file is touched: the process end frees it, so a crash leaves no stale lock.
//! On targets that have no `flock` (not unix) the claim is always granted and the single-instance plugin stays the only guard there.

use std::path::Path;

/// The file the claim locks, in the state folder.
pub const LOCK_FILE: &str = "studio-instance.lock";

/// The lock while it is held; dropping it (or the process ending) frees it.
pub struct InstanceLock {
    _file: Option<std::fs::File>,
}

/// What a start learns from its claim.
pub enum Claim {
    /// This start holds the lock.
    Held(InstanceLock),
    /// Another studio holds the lock: this start is a second one.
    Taken,
    /// The lock could not be made or taken, for this reason; the start goes on.
    Unavailable(String),
}

/// Takes the exclusive lock on `state_dir/studio-instance.lock` without waiting (`flock` with LOCK_EX | LOCK_NB). The folder and the file
/// are made if missing; a folder or file that cannot be made or opened is Unavailable. On targets without `flock` the claim is granted.
pub fn claim(state_dir: &Path) -> Claim {
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        if let Err(error) = std::fs::create_dir_all(state_dir) {
            return Claim::Unavailable(format!("cannot make {}: {error}", state_dir.display()));
        }
        let path = state_dir.join(LOCK_FILE);
        let file = match std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(&path) {
            Ok(file) => file,
            Err(error) => return Claim::Unavailable(format!("cannot open {}: {error}", path.display())),
        };
        // SAFETY: the descriptor belongs to `file`, which stays open for as long as the claim is held.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return Claim::Held(InstanceLock { _file: Some(file) });
        }
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::EWOULDBLOCK) {
            Claim::Taken
        } else {
            Claim::Unavailable(format!("cannot lock {}: {error}", path.display()))
        }
    }
    #[cfg(not(unix))]
    {
        let _ = state_dir;
        Claim::Held(InstanceLock { _file: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;

    #[test]
    fn a_claim_is_free_again_once_its_holder_is_dropped() {
        let dir = TestDir::new("instance-free");
        let first = claim(&dir);
        assert!(matches!(first, Claim::Held(_)), "the first claim is held");
        drop(first);
        assert!(matches!(claim(&dir), Claim::Held(_)), "once dropped, the lock is free again");
    }

    #[test]
    fn a_claim_over_a_folder_that_cannot_be_made_is_unavailable() {
        // The folder's parent is a regular file, so the folder cannot be made.
        let dir = TestDir::new("instance-unavailable");
        let blocker = dir.join("a-file");
        std::fs::write(&blocker, "not a folder").unwrap();
        let state = blocker.join("state");
        assert!(matches!(claim(&state), Claim::Unavailable(_)), "a folder that cannot be made answers Unavailable");
    }
}
