//! One-time adoption of the GOAT 1 Antigravity sign-in into GOAT 2's private profile.
//!
//! GOAT 1 and GOAT 2 both run `agy` with a private profile per provider instance, keyed by the
//! SHA-256 of the instance id (v1 `resolveAntigravityInstanceDirectories`,
//! `apps/server/src/provider/antigravityAuthSupport.ts:190-200` @ `916b5ccc1`; here
//! [super::antigravity_auth::instance_directories]). The runtime keeps its sign-in in that profile
//! only: v1 points `GEMINI_HOME` at the profile and forces file storage
//! (`AGY_ACP_FORCE_FILE_STORAGE`, antigravityAuthSupport.ts:234-238) and links nothing but skills
//! and rule files from `~/.gemini` (:496-509), so there is no fallback to the person's own agy
//! sign-in. The sign-in files are the profile's `antigravity-acp/antigravity-oauth-token` (agy
//! CLI) and `antigravity-acp/acp_token.json` (the older ACP harness), the pair v1 reads as the
//! profile's account (`antigravityUsageLimits.ts:228-233`). GOAT 1's homes are `~/.goat` (the
//! headless server), `~/.goat/desktop`, `~/.goat/desktop-nightly` and the legacy `~/.t3`
//! (`otherGoatHomes.ts:22-30`), each keeping its state in `userdata` (`config.ts:149-152`).
//!
//! GOAT 2 reads none of them, so a person signed in to Antigravity in GOAT 1 was asked to sign in
//! again. [adopt] copies GOAT 1's sign-in once per profile:
//! - only when the GOAT 2 profile holds neither sign-in file (an existing file is never replaced);
//! - from the GOAT 1 profile of the same instance whose sign-in file changed last;
//! - each file opened without following links, a regular file of at most 64 KiB, written 0600
//!   through a private temp file and a hard link, so a partial file never appears;
//! - never logged: callers log fixed messages, never paths or contents.
//!
//! [MARKER] records that the check ran, whatever it found, so a later GOAT 2 sign-out (agy's ACP
//! `logout` removes the file) is not undone by copying GOAT 1's sign-in again.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The profile's sign-in files, under `antigravity-acp` (v1 antigravityUsageLimits.ts:228-233).
pub const SIGN_IN_FILES: [&str; 2] = ["antigravity-oauth-token", "acp_token.json"];
/// Written into the GOAT 2 profile's `antigravity-acp` once the adoption check has run.
pub const MARKER: &str = "goat1-sign-in-checked";
/// A sign-in file is a few hundred bytes; anything larger is not one.
const MAX_SIGN_IN_BYTES: u64 = 64 * 1024;
/// v1 `otherGoatHomes.ts:22-30`: the headless server, the desktop app, the nightly desktop app and
/// the legacy home, under the person's home.
const GOAT1_HOMES: [&[&str]; 4] = [
    &[".goat"],
    &[".goat", "desktop"],
    &[".goat", "desktop-nightly"],
    &[".t3"],
];

/// What [adopt] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Adoption {
    /// The check already ran for this profile.
    AlreadyChecked,
    /// The GOAT 2 profile has its own sign-in; nothing was copied.
    AlreadySignedIn,
    /// No GOAT 1 profile of this instance holds a usable sign-in.
    NoGoat1SignIn,
    /// GOAT 1's sign-in files were copied (how many).
    Adopted { files: usize },
}

/// The `antigravity-acp` folders of the GOAT 1 profiles for the instance `key`
/// ([super::antigravity_auth::instance_key]), in v1's home order.
pub fn goat1_acp_directories(user_home: &Path, key: &str) -> Vec<PathBuf> {
    GOAT1_HOMES
        .iter()
        .map(|parts| {
            let mut home = user_home.to_path_buf();
            home.extend(parts.iter());
            home.join("userdata")
                .join("providers")
                .join("antigravity")
                .join(key)
                .join("antigravity-acp")
        })
        .collect()
}

/// Copy GOAT 1's Antigravity sign-in for the instance `key` into the GOAT 2 profile folder
/// `acp_directory` (which must exist) once; see the module docs. An error leaves no marker, so the
/// next start tries again.
pub fn adopt(acp_directory: &Path, user_home: &Path, key: &str) -> std::io::Result<Adoption> {
    let marker = acp_directory.join(MARKER);
    if std::fs::symlink_metadata(&marker).is_ok() {
        return Ok(Adoption::AlreadyChecked);
    }
    let signed_in = SIGN_IN_FILES
        .iter()
        .any(|name| std::fs::symlink_metadata(acp_directory.join(name)).is_ok());
    let adoption = if signed_in {
        Adoption::AlreadySignedIn
    } else if let Some(source) = newest_goat1_profile(user_home, key) {
        let mut files = 0;
        for name in SIGN_IN_FILES {
            if let Some(bytes) = read_sign_in_file(&source.join(name))?
                && write_new_private(acp_directory, name, &bytes)?
            {
                files += 1;
            }
        }
        if files == 0 {
            Adoption::NoGoat1SignIn
        } else {
            Adoption::Adopted { files }
        }
    } else {
        Adoption::NoGoat1SignIn
    };
    write_new_private(acp_directory, MARKER, b"1\n")?;
    Ok(adoption)
}

/// A GOAT 1 sign-in file worth reading: a regular file (not a link), 1..=64 KiB. Its change time.
fn sign_in_file_changed(path: &Path) -> Option<SystemTime> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    (meta.file_type().is_file() && (1..=MAX_SIGN_IN_BYTES).contains(&meta.len()))
        .then(|| meta.modified().unwrap_or(SystemTime::UNIX_EPOCH))
}

/// The GOAT 1 `antigravity-acp` folder whose sign-in file changed last (the first in v1's home order
/// on a tie). None: no GOAT 1 profile of this instance holds one.
fn newest_goat1_profile(user_home: &Path, key: &str) -> Option<PathBuf> {
    let mut newest: Option<(SystemTime, PathBuf)> = None;
    for directory in goat1_acp_directories(user_home, key) {
        let Some(changed) = SIGN_IN_FILES
            .iter()
            .filter_map(|name| sign_in_file_changed(&directory.join(name)))
            .max()
        else {
            continue;
        };
        if newest.as_ref().is_none_or(|(time, _)| changed > *time) {
            newest = Some((changed, directory));
        }
    }
    newest.map(|(_, directory)| directory)
}

/// The sign-in file at `path`, opened without following a link (and without blocking on a FIFO),
/// when it is a regular file of 1..=64 KiB. None: absent or not a sign-in file.
fn read_sign_in_file(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    let mut options = std::fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(not(unix))]
    if std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Ok(None);
    }
    let file = match options.open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        // ELOOP: the name is a link, which is not followed.
        #[cfg(unix)]
        Err(error) if error.raw_os_error() == Some(libc::ELOOP) => return Ok(None),
        // A folder where the file should be (EISDIR on some systems).
        Err(error) if error.kind() == std::io::ErrorKind::IsADirectory => return Ok(None),
        Err(error) => return Err(error),
    };
    let meta = file.metadata()?;
    if !meta.file_type().is_file() || !(1..=MAX_SIGN_IN_BYTES).contains(&meta.len()) {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    file.take(MAX_SIGN_IN_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_SIGN_IN_BYTES {
        return Ok(None);
    }
    Ok(Some(bytes))
}

/// Write `bytes` to `directory/name` (0600 on Unix) only when nothing is there: a private temp
/// file is written and synced, then hard-linked into place, which fails rather than replace an
/// existing file. False: something was already there.
fn write_new_private(directory: &Path, name: &str, bytes: &[u8]) -> std::io::Result<bool> {
    let temp = directory.join(format!(".{name}.{}.tmp", uuid::Uuid::new_v4().simple()));
    let mut options = std::fs::File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let written = options.open(&temp).and_then(|mut file| {
        file.write_all(bytes)?;
        file.sync_all()
    });
    let linked = written.and_then(|()| std::fs::hard_link(&temp, directory.join(name)));
    let _ = std::fs::remove_file(&temp);
    match linked {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const KEY: &str = "ac0a3dfd6dddb20962cecff6ee5fe65e19d3923be20e52c5ab52ff877f7e4c32";

    struct Fixture {
        _dir: tempfile::TempDir,
        home: PathBuf,
        target: PathBuf,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let target = dir
            .path()
            .join("goat2/providers/antigravity")
            .join(KEY)
            .join("antigravity-acp");
        std::fs::create_dir_all(&target).unwrap();
        Fixture {
            _dir: dir,
            home,
            target,
        }
    }

    /// A GOAT 1 sign-in file under `home_parts` (relative to the person's home), changed `age` ago.
    fn goat1_file(home: &Path, home_parts: &str, name: &str, body: &str, age: Duration) -> PathBuf {
        let dir = home
            .join(home_parts)
            .join("userdata/providers/antigravity")
            .join(KEY)
            .join("antigravity-acp");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, body).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::now() - age).unwrap();
        path
    }

    fn read(path: &Path) -> Option<String> {
        std::fs::read_to_string(path).ok()
    }

    #[test]
    fn the_goat1_homes_follow_v1() {
        let dirs = goat1_acp_directories(Path::new("/u"), KEY);
        let expected: Vec<PathBuf> = [".goat", ".goat/desktop", ".goat/desktop-nightly", ".t3"]
            .iter()
            .map(|home| {
                Path::new("/u")
                    .join(home)
                    .join("userdata/providers/antigravity")
                    .join(KEY)
                    .join("antigravity-acp")
            })
            .collect();
        assert_eq!(dirs, expected);
    }

    /// The owner's case: GOAT 1 is signed in, GOAT 2's profile is not. The newest GOAT 1 profile's
    /// sign-in files arrive private, and the check is recorded.
    #[test]
    fn a_profile_without_a_sign_in_adopts_the_newest_goat1_sign_in() {
        let f = fixture();
        goat1_file(
            &f.home,
            ".goat",
            "antigravity-oauth-token",
            "older",
            Duration::from_secs(600),
        );
        goat1_file(
            &f.home,
            ".goat/desktop-nightly",
            "antigravity-oauth-token",
            "newer",
            Duration::from_secs(60),
        );
        goat1_file(
            &f.home,
            ".goat/desktop-nightly",
            "acp_token.json",
            "{\"harness\":1}",
            Duration::from_secs(120),
        );

        assert_eq!(
            adopt(&f.target, &f.home, KEY).unwrap(),
            Adoption::Adopted { files: 2 }
        );
        assert_eq!(
            read(&f.target.join("antigravity-oauth-token")).as_deref(),
            Some("newer")
        );
        assert_eq!(
            read(&f.target.join("acp_token.json")).as_deref(),
            Some("{\"harness\":1}")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for name in SIGN_IN_FILES {
                let mode = std::fs::metadata(f.target.join(name))
                    .unwrap()
                    .permissions()
                    .mode();
                assert_eq!(mode & 0o777, 0o600, "{name}");
            }
        }
        assert!(f.target.join(MARKER).exists());
        let leftovers: Vec<_> = std::fs::read_dir(&f.target)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    /// GOAT 2's own sign-in wins: nothing is copied over or beside it.
    #[test]
    fn a_profile_with_its_own_sign_in_is_left_alone() {
        let f = fixture();
        goat1_file(
            &f.home,
            ".goat",
            "antigravity-oauth-token",
            "goat1",
            Duration::from_secs(1),
        );
        std::fs::write(f.target.join("acp_token.json"), "goat2").unwrap();

        assert_eq!(
            adopt(&f.target, &f.home, KEY).unwrap(),
            Adoption::AlreadySignedIn
        );
        assert_eq!(
            read(&f.target.join("acp_token.json")).as_deref(),
            Some("goat2")
        );
        assert!(!f.target.join("antigravity-oauth-token").exists());
        assert!(f.target.join(MARKER).exists());
    }

    /// The check runs once: signing out of GOAT 2 later does not bring GOAT 1's sign-in back.
    #[test]
    fn a_sign_out_after_the_adoption_is_not_undone() {
        let f = fixture();
        goat1_file(
            &f.home,
            ".goat",
            "antigravity-oauth-token",
            "goat1",
            Duration::from_secs(1),
        );
        assert_eq!(
            adopt(&f.target, &f.home, KEY).unwrap(),
            Adoption::Adopted { files: 1 }
        );

        std::fs::remove_file(f.target.join("antigravity-oauth-token")).unwrap();
        assert_eq!(
            adopt(&f.target, &f.home, KEY).unwrap(),
            Adoption::AlreadyChecked
        );
        assert!(!f.target.join("antigravity-oauth-token").exists());
    }

    #[test]
    fn without_a_goat1_sign_in_nothing_is_copied_and_the_check_is_recorded() {
        let f = fixture();
        assert_eq!(
            adopt(&f.target, &f.home, KEY).unwrap(),
            Adoption::NoGoat1SignIn
        );
        assert!(f.target.join(MARKER).exists());
        for name in SIGN_IN_FILES {
            assert!(!f.target.join(name).exists());
        }
    }

    /// A GOAT 1 "sign-in" that is a link, a folder, empty or too large is not one: links are not
    /// followed out of the GOAT 1 profile.
    #[cfg(unix)]
    #[test]
    fn links_and_odd_files_in_the_goat1_profile_are_not_copied() {
        let f = fixture();
        let elsewhere = f.home.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("secret"), "not a sign-in").unwrap();
        let link = goat1_file(
            &f.home,
            ".goat",
            "antigravity-oauth-token",
            "",
            Duration::from_secs(1),
        );
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(elsewhere.join("secret"), &link).unwrap();
        let big = "x".repeat(MAX_SIGN_IN_BYTES as usize + 1);
        goat1_file(
            &f.home,
            ".goat/desktop",
            "antigravity-oauth-token",
            &big,
            Duration::from_secs(1),
        );
        goat1_file(
            &f.home,
            ".t3",
            "antigravity-oauth-token",
            "",
            Duration::from_secs(1),
        );
        let folder = goat1_file(
            &f.home,
            ".goat/desktop-nightly",
            "acp_token.json",
            "",
            Duration::from_secs(1),
        );
        std::fs::remove_file(&folder).unwrap();
        std::fs::create_dir(&folder).unwrap();

        assert_eq!(
            adopt(&f.target, &f.home, KEY).unwrap(),
            Adoption::NoGoat1SignIn
        );
        for name in SIGN_IN_FILES {
            assert!(
                std::fs::symlink_metadata(f.target.join(name)).is_err(),
                "{name}"
            );
        }
    }

    /// Another instance's GOAT 1 profile is not this instance's sign-in.
    #[test]
    fn only_the_same_instance_is_adopted() {
        let f = fixture();
        let other = "0".repeat(64);
        let dir = f
            .home
            .join(".goat/userdata/providers/antigravity")
            .join(&other)
            .join("antigravity-acp");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("antigravity-oauth-token"), "other account").unwrap();

        assert_eq!(
            adopt(&f.target, &f.home, KEY).unwrap(),
            Adoption::NoGoat1SignIn
        );
        assert!(!f.target.join("antigravity-oauth-token").exists());
    }
}
