//! Where a member's keys live (design K8, 6.2): one macOS keychain item per kind and server
//! ("Pegboard Device Key" / "Pegboard Relay Key", account = the server's public origin,
//! value = the 64-byte seed). Development and test builds may use a directory of 0600 files
//! instead (`PEGBOARD_TEST_KEYSTORE_DIR`, a test hook: a release build never reads it).

use pegboard_tunnel::{Kind, MemberKeys};
use std::io;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

/// The test hook that picks the file store.
pub const TEST_KEYSTORE_ENV: &str = "PEGBOARD_TEST_KEYSTORE_DIR";

pub trait KeyStore: Send + Sync {
    /// The keys of `kind` for `server`, if there are any.
    fn load(&self, kind: Kind, server: &str) -> io::Result<Option<MemberKeys>>;
    /// Makes and keeps new keys; fails with `AlreadyExists` when there are some.
    fn create(&self, kind: Kind, server: &str) -> io::Result<MemberKeys>;
    /// Forgets the keys (no error when there are none).
    fn delete(&self, kind: Kind, server: &str) -> io::Result<()>;
}

/// The keychain item's service name for `kind`.
pub fn service_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Device => "Pegboard Device Key",
        Kind::Relay => "Pegboard Relay Key",
    }
}

/// The store this build uses: the file store when the test hook names a directory (never in a
/// release build), else the keychain.
pub fn default_store() -> Box<dyn KeyStore> {
    match choose(pegboard_core::testenv::var(TEST_KEYSTORE_ENV)) {
        Some(dir) => Box::new(FileStore::new(dir)),
        None => keychain(),
    }
}

/// The file store's directory from the hook's value as the test hooks see it (`None` in a
/// release build, see `pegboard_core::testenv::var_in`).
fn choose(hook: Option<String>) -> Option<PathBuf> {
    hook.filter(|d| !d.is_empty()).map(PathBuf::from)
}

fn too_short() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "the stored key is not 64 bytes")
}

fn seed_of(bytes: &[u8]) -> io::Result<Zeroizing<[u8; 64]>> {
    let mut seed = Zeroizing::new([0u8; 64]);
    if bytes.len() != 64 {
        return Err(too_short());
    }
    seed.copy_from_slice(bytes);
    Ok(seed)
}

/// Keys as 0600 files in one directory (development and test builds only).
pub struct FileStore {
    dir: PathBuf,
}

impl FileStore {
    pub fn new(dir: impl Into<PathBuf>) -> FileStore {
        FileStore { dir: dir.into() }
    }

    fn path(&self, kind: Kind, server: &str) -> PathBuf {
        let h = pegboard_tunnel::sha256(server.as_bytes());
        self.dir.join(format!(
            "{}-{}.key",
            kind.as_str(),
            data_encoding::HEXLOWER.encode(&h[..8])
        ))
    }
}

impl KeyStore for FileStore {
    fn load(&self, kind: Kind, server: &str) -> io::Result<Option<MemberKeys>> {
        match std::fs::read(self.path(kind, server)) {
            Ok(b) => {
                let b = Zeroizing::new(b);
                Ok(Some(MemberKeys::from_seed(&*seed_of(&b)?)))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn create(&self, kind: Kind, server: &str) -> io::Result<MemberKeys> {
        use std::io::Write;
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.dir)?;
        // A directory that was there already gets the same: owner only.
        std::fs::set_permissions(
            &self.dir,
            std::os::unix::fs::PermissionsExt::from_mode(0o700),
        )?;
        let keys = MemberKeys::generate();
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(self.path(kind, server))?;
        f.write_all(&keys.seed()[..])?;
        f.sync_all()?;
        Ok(keys)
    }

    fn delete(&self, kind: Kind, server: &str) -> io::Result<()> {
        match std::fs::remove_file(self.path(kind, server)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// The macOS keychain store.
#[cfg(target_os = "macos")]
pub struct KeychainStore;

#[cfg(target_os = "macos")]
impl KeyStore for KeychainStore {
    fn load(&self, kind: Kind, server: &str) -> io::Result<Option<MemberKeys>> {
        use security_framework::passwords::get_generic_password;
        match get_generic_password(service_name(kind), server) {
            Ok(b) => {
                let b = Zeroizing::new(b);
                Ok(Some(MemberKeys::from_seed(&*seed_of(&b)?)))
            }
            Err(e) if e.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(None),
            Err(e) => Err(keychain_error(e)),
        }
    }

    fn create(&self, kind: Kind, server: &str) -> io::Result<MemberKeys> {
        use security_framework::passwords::set_generic_password_options;
        use security_framework::passwords_options::PasswordOptions;
        if self.load(kind, server)?.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "there are keys for this server already",
            ));
        }
        let keys = MemberKeys::generate();
        let mut opts = PasswordOptions::new_generic_password(service_name(kind), server);
        opts.set_label(&format!("{} ({server})", service_name(kind)));
        set_generic_password_options(&keys.seed()[..], opts).map_err(keychain_error)?;
        Ok(keys)
    }

    fn delete(&self, kind: Kind, server: &str) -> io::Result<()> {
        use security_framework::passwords::delete_generic_password;
        match delete_generic_password(service_name(kind), server) {
            Err(e) if e.code() != ERR_SEC_ITEM_NOT_FOUND => Err(keychain_error(e)),
            _ => Ok(()),
        }
    }
}

#[cfg(target_os = "macos")]
const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;

#[cfg(target_os = "macos")]
fn keychain_error(e: security_framework::base::Error) -> io::Error {
    io::Error::other(format!("keychain error {}", e.code()))
}

#[cfg(target_os = "macos")]
fn keychain() -> Box<dyn KeyStore> {
    Box::new(KeychainStore)
}

/// No keychain on this OS (phase 7 adds Linux and Windows).
#[cfg(not(target_os = "macos"))]
struct NoStore;

#[cfg(not(target_os = "macos"))]
impl KeyStore for NoStore {
    fn load(&self, _: Kind, _: &str) -> io::Result<Option<MemberKeys>> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "no key store on this OS",
        ))
    }
    fn create(&self, _: Kind, _: &str) -> io::Result<MemberKeys> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "no key store on this OS",
        ))
    }
    fn delete(&self, _: Kind, _: &str) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(not(target_os = "macos"))]
fn keychain() -> Box<dyn KeyStore> {
    Box::new(NoStore)
}

/// Whether `p` is a 0600 regular file (for tests and checks).
pub fn is_private_file(p: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file() && m.mode() & 0o777 == 0o600)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVER: &str = "https://pegboard.example.invalid";

    #[test]
    fn file_store_tightens_an_existing_directory() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let keys = dir.path().join("keys");
        std::fs::create_dir(&keys).unwrap();
        std::fs::set_permissions(&keys, std::fs::Permissions::from_mode(0o755)).unwrap();
        FileStore::new(&keys).create(Kind::Device, SERVER).unwrap();
        assert_eq!(std::fs::metadata(&keys).unwrap().mode() & 0o777, 0o700);
    }

    #[test]
    fn file_store_creates_0600_and_refuses_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let store = FileStore::new(dir.path().join("keys"));
        assert!(store.load(Kind::Device, SERVER).unwrap().is_none());
        let k = store.create(Kind::Device, SERVER).unwrap();
        let path = store.path(Kind::Device, SERVER);
        assert!(is_private_file(&path));
        {
            use std::os::unix::fs::MetadataExt;
            let m = std::fs::metadata(dir.path().join("keys")).unwrap();
            assert_eq!(m.mode() & 0o777, 0o700);
        }
        let err = store.create(Kind::Device, SERVER).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        let again = store.load(Kind::Device, SERVER).unwrap().unwrap();
        assert_eq!(again.public(), k.public());
        // Another kind or another server is another key.
        assert!(store.load(Kind::Relay, SERVER).unwrap().is_none());
        assert!(store
            .load(Kind::Device, "https://other.example.invalid")
            .unwrap()
            .is_none());
        store.delete(Kind::Device, SERVER).unwrap();
        store.delete(Kind::Device, SERVER).unwrap();
        assert!(store.load(Kind::Device, SERVER).unwrap().is_none());
        // The file name does not carry the server's name.
        assert!(!path.to_string_lossy().contains("example"));
    }

    #[test]
    fn file_store_is_ignored_in_a_release_build() {
        use pegboard_core::testenv::var_in;
        let dir = Some("/somewhere".to_owned());
        assert_eq!(choose(var_in(true, true, dir.clone())), None);
        assert_eq!(choose(var_in(false, false, dir.clone())), None);
        assert_eq!(
            choose(var_in(false, true, dir)),
            Some(PathBuf::from("/somewhere"))
        );
        assert_eq!(choose(var_in(false, true, Some(String::new()))), None);
    }

    /// Run once on the test machine where a person can see a keychain prompt:
    /// `cargo test -p pegboard-remote keychain_store_roundtrip -- --ignored`.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn keychain_store_roundtrip() {
        let server = "https://keychain-test.example.invalid";
        let store = KeychainStore;
        store.delete(Kind::Relay, server).unwrap();
        let k = store.create(Kind::Relay, server).unwrap();
        assert_eq!(
            store.create(Kind::Relay, server).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(
            store.load(Kind::Relay, server).unwrap().unwrap().public(),
            k.public()
        );
        store.delete(Kind::Relay, server).unwrap();
        assert!(store.load(Kind::Relay, server).unwrap().is_none());
    }
}
