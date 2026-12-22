use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use argon2::{Argon2, PasswordHash};
use tokio::sync::Semaphore;

use crate::error::{Error, Result};

/// Passwords are hashed and checked off the async threads, a few at a time, because each one
/// takes tens of megabytes.
pub struct Hasher {
    permits: Semaphore,
    dummy: String,
}

const CONCURRENT_HASHES: usize = 4;

impl Hasher {
    pub fn new() -> Result<Self> {
        Ok(Self {
            permits: Semaphore::new(CONCURRENT_HASHES),
            dummy: hash_now("a password nobody has")?,
        })
    }

    pub async fn hash(&self, password: String) -> Result<String> {
        self.run(move || hash_now(&password)).await?
    }

    pub async fn verify(&self, password: String, hash: String) -> Result<bool> {
        self.run(move || Ok(verify_now(&password, &hash))).await?
    }

    /// Does the work of a check for a name that has no account, so timing does not tell.
    pub async fn verify_nobody(&self, password: String) -> Result<()> {
        self.verify(password, self.dummy.clone()).await.map(drop)
    }

    async fn run<T: Send + 'static>(&self, work: impl FnOnce() -> T + Send + 'static) -> Result<T> {
        let _permit = self
            .permits
            .acquire()
            .await
            .map_err(|_| Error::internal("the hasher is closed"))?;
        tokio::task::spawn_blocking(work)
            .await
            .map_err(|_| Error::internal("a hashing task panicked"))
    }
}

fn hash_now(password: &str) -> Result<String> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|hash| hash.to_string())
        .map_err(|_| Error::internal("could not hash the password"))
}

fn verify_now(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|hash| {
        Argon2::default()
            .verify_password(password.as_bytes(), &hash)
            .is_ok()
    })
}
