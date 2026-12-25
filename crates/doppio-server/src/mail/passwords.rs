//! The passwords of mailboxes, one file each. They are not in the database, so a backup of it
//! does not hold them.

use std::collections::HashSet;
use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;

use uuid::Uuid;

/// It has no `Debug` or `Display`, so it cannot end up in a log or a message.
#[derive(Clone, PartialEq, Eq)]
pub struct Password(String);

impl Password {
    pub fn new(text: String) -> Self {
        Self(text)
    }

    pub(super) fn expose(&self) -> &str {
        &self.0
    }
}

#[derive(Clone)]
pub struct Passwords {
    dir: PathBuf,
}

impl Passwords {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// Stores the password for a connection. The file is whole or not there.
    pub async fn put(&self, connection: Uuid, password: Password) -> io::Result<()> {
        self.on_disk(move |dir| {
            DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
            fs::set_permissions(&dir, Permissions::from_mode(0o700))?;
            let mut path = dir.join(format!("{connection}.part"));
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)?;
            let result = (|| {
                file.write_all(password.0.as_bytes())?;
                file.sync_all()?;
                let saved = dir.join(connection.to_string());
                fs::rename(&path, &saved)?;
                path = saved;
                File::open(&dir)?.sync_all()
            })();
            if result.is_err() {
                // If removal also fails, the next sweep retries it.
                let _ = fs::remove_file(path);
            }
            result
        })
        .await
    }

    pub async fn get(&self, connection: Uuid) -> io::Result<Option<Password>> {
        self.on_disk(
            move |dir| match fs::read_to_string(dir.join(connection.to_string())) {
                Ok(text) => Ok(Some(Password(text))),
                Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
                Err(err) => Err(err),
            },
        )
        .await
    }

    /// Removes interrupted writes and the passwords of connections that are gone.
    pub async fn keep_only(&self, connections: HashSet<Uuid>) -> io::Result<()> {
        self.on_disk(move |dir| {
            let entries = match fs::read_dir(&dir) {
                Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
                entries => entries?,
            };
            for entry in entries {
                let entry = entry?;
                let name = entry.file_name();
                let Some(name) = name.to_str() else { continue };
                let part = name.strip_suffix(".part");
                let stem = part.unwrap_or(name);
                if let Ok(id) = Uuid::parse_str(stem)
                    && id.to_string() == stem
                    && (part.is_some() || !connections.contains(&id))
                    && entry.file_type()?.is_file()
                {
                    fs::remove_file(entry.path())?;
                }
            }
            Ok(())
        })
        .await
    }

    async fn on_disk<T: Send + 'static>(
        &self,
        work: impl FnOnce(PathBuf) -> io::Result<T> + Send + 'static,
    ) -> io::Result<T> {
        let dir = self.dir.clone();
        tokio::task::spawn_blocking(move || work(dir)).await?
    }
}
