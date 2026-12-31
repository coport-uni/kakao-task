//! Encrypted storage of the app key and the tokens.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

const CREDENTIAL_FILE: &str = "credentials.bin";
const TEMPORARY_FILE: &str = "credentials.tmp";
const LOCK_FILE: &str = "credentials.lock";

/// Everything a login leaves behind. It has no `Debug`, so that it cannot
/// reach a log by accident. Times are seconds since the Unix epoch.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credentials {
    pub client_id: String,
    pub client_secret: String,
    pub access_token: String,
    pub access_expires_at: u64,
    pub refresh_token: String,
    pub refresh_expires_at: u64,
    pub scopes: Vec<String>,
}

/// Why the stored credentials cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreError {
    /// There was no login yet.
    Missing,
    /// The file was changed, or belongs to another Windows user.
    Damaged,
    /// The file system or the encryption service failed.
    Unavailable,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Missing => "no login is stored yet",
            Self::Damaged => "the stored login cannot be decrypted",
            Self::Unavailable => "the stored login cannot be accessed",
        })
    }
}

impl std::error::Error for StoreError {}

/// The encryption could not be carried out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CipherError;

/// Encrypts the credential file. A trait, because the real one exists on
/// Windows only. Threads may share it, as they share the client.
pub trait Cipher: Send + Sync {
    /// Encrypts `plain`.
    fn encrypt(&self, plain: &[u8]) -> Result<Vec<u8>, CipherError>;

    /// Decrypts what `encrypt` returned, and fails if it was changed.
    fn decrypt(&self, secret: &[u8]) -> Result<Vec<u8>, CipherError>;
}

/// Reads and replaces the credential file in one folder.
pub struct CredentialStore {
    directory: PathBuf,
    cipher: Box<dyn Cipher>,
}

/// The right to replace the file. Other processes wait until it is
/// dropped, so nobody overwrites a newer token with an older one.
pub struct LockedStore<'a> {
    store: &'a CredentialStore,
    _lock: File,
}

impl CredentialStore {
    /// Creates a store in `directory`, which is made on the first lock.
    pub fn new(directory: PathBuf, cipher: Box<dyn Cipher>) -> Self {
        Self { directory, cipher }
    }

    /// Reads the credentials. This needs no lock, because the file is
    /// only ever replaced as a whole.
    pub fn load(&self) -> Result<Credentials, StoreError> {
        let path = self.directory.join(CREDENTIAL_FILE);
        let secret = fs::read(path).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => StoreError::Missing,
            _ => StoreError::Unavailable,
        })?;
        let plain = self
            .cipher
            .decrypt(&secret)
            .map_err(|_| StoreError::Damaged)?;
        serde_json::from_slice(&plain).map_err(|_| StoreError::Damaged)
    }

    /// Waits for the lock that `save` needs. Windows releases it when its
    /// process ends, also after a crash.
    pub fn lock(&self) -> Result<LockedStore<'_>, StoreError> {
        let lock = || -> io::Result<File> {
            fs::create_dir_all(&self.directory)?;
            let file = File::create(self.directory.join(LOCK_FILE))?;
            file.lock()?;
            Ok(file)
        };
        Ok(LockedStore {
            store: self,
            _lock: lock().map_err(|_| StoreError::Unavailable)?,
        })
    }
}

impl LockedStore<'_> {
    /// Reads the credentials as they are now that nobody can change them.
    pub fn load(&self) -> Result<Credentials, StoreError> {
        self.store.load()
    }

    /// Replaces the credentials. The new file is complete on disk before
    /// it takes the old one's place, so a crash leaves one of the two.
    pub fn save(&self, credentials: &Credentials) -> Result<(), StoreError> {
        let directory = &self.store.directory;
        let plain = serde_json::to_vec(credentials)
            .map_err(|_| StoreError::Unavailable)?;
        let secret = self
            .store
            .cipher
            .encrypt(&plain)
            .map_err(|_| StoreError::Unavailable)?;
        let replace = || -> io::Result<()> {
            let temporary = directory.join(TEMPORARY_FILE);
            let mut file = File::create(&temporary)?;
            file.write_all(&secret)?;
            file.sync_all()?;
            drop(file);
            fs::rename(temporary, directory.join(CREDENTIAL_FILE))
        };
        replace().map_err(|_| StoreError::Unavailable)
    }
}
