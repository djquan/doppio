use std::net::SocketAddr;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ConfigError(String);

#[derive(Debug, Clone)]
pub struct Config {
    pub data_dir: PathBuf,
    /// Where copies of the database go. Best on another disk.
    pub backup_dir: PathBuf,
    pub listen: SocketAddr,
    /// The built web app. Without it the server is the API alone.
    pub web_dir: Option<PathBuf>,
    /// 0 keeps everything.
    pub feed_retention_days: u32,
    /// Lifts the fetcher's public-address check, for tests.
    pub allow_private_network: bool,
    /// Keep remote images in newly imported mail.
    pub newsletter_images: bool,
    /// The most the image cache keeps on disk.
    pub image_cache_bytes: u64,
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let get = |key: &str| get(key).filter(|value| !value.trim().is_empty());
        let listen = get("DOPPIO_LISTEN").unwrap_or_else(|| "127.0.0.1:7380".to_owned());
        let retention = get("DOPPIO_FEED_RETENTION_DAYS").unwrap_or_else(|| "90".to_owned());
        let image_mb = get("DOPPIO_IMAGE_CACHE_MB").unwrap_or_else(|| "2048".to_owned());
        let flag = |name, default| match get(name).as_deref() {
            None => Ok(default),
            Some("1" | "true") => Ok(true),
            Some("0" | "false") => Ok(false),
            Some(_) => Err(ConfigError(format!("{name} must be 0 or 1"))),
        };
        let data_dir =
            get("DOPPIO_DATA_DIR").map_or_else(|| PathBuf::from("./data"), PathBuf::from);
        Ok(Self {
            backup_dir: get("DOPPIO_BACKUP_DIR")
                .map_or_else(|| data_dir.join("backups"), PathBuf::from),
            data_dir,
            listen: listen.parse().map_err(|_| {
                ConfigError(format!(
                    "DOPPIO_LISTEN must look like 127.0.0.1:7380, not {listen:?}"
                ))
            })?,
            web_dir: get("DOPPIO_WEB_DIR").map(PathBuf::from),
            feed_retention_days: retention.parse().map_err(|_| {
                ConfigError(format!(
                    "DOPPIO_FEED_RETENTION_DAYS must be a number, not {retention:?}"
                ))
            })?,
            image_cache_bytes: image_mb
                .parse::<u64>()
                .map_err(|_| {
                    ConfigError(format!(
                        "DOPPIO_IMAGE_CACHE_MB must be a number, not {image_mb:?}"
                    ))
                })?
                .saturating_mul(1024 * 1024),
            allow_private_network: flag("DOPPIO_ALLOW_PRIVATE_NETWORK", false)?,
            newsletter_images: flag("DOPPIO_NEWSLETTER_IMAGES", true)?,
        })
    }

    pub fn database_path(&self) -> PathBuf {
        self.data_dir.join("doppio.db")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
        Config::from_lookup(|key| {
            pairs
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| (*value).to_owned())
        })
    }

    #[test]
    fn defaults_apply_when_nothing_is_set() {
        let config = config(&[]).expect("defaults are valid");
        assert_eq!(config.data_dir, PathBuf::from("./data"));
        assert_eq!(config.backup_dir, PathBuf::from("./data/backups"));
        assert_eq!(config.listen.to_string(), "127.0.0.1:7380");
        assert_eq!(config.feed_retention_days, 90);
        assert!(!config.allow_private_network);
        assert!(config.newsletter_images);
        assert!(config.web_dir.is_none());
        assert_eq!(config.image_cache_bytes, 2048 * 1024 * 1024);
    }

    #[test]
    fn newsletters_can_omit_images_without_enabling_private_addresses() {
        for value in ["false", "0"] {
            let config = config(&[("DOPPIO_NEWSLETTER_IMAGES", value)]).expect("valid setting");
            assert!(!config.newsletter_images);
            assert!(!config.allow_private_network);
        }
        let err = config(&[("DOPPIO_NEWSLETTER_IMAGES", "never")]).expect_err("invalid setting");
        assert!(err.to_string().contains("DOPPIO_NEWSLETTER_IMAGES"));
    }

    #[test]
    fn a_bad_value_names_the_variable() {
        let err = config(&[("DOPPIO_LISTEN", "nope")]).expect_err("rejected");
        assert!(err.to_string().contains("DOPPIO_LISTEN"));
        let err = config(&[("DOPPIO_IMAGE_CACHE_MB", "lots")]).expect_err("rejected");
        assert!(err.to_string().contains("DOPPIO_IMAGE_CACHE_MB"));
        let err = config(&[("DOPPIO_ALLOW_PRIVATE_NETWORK", "maybe")]).expect_err("rejected");
        assert!(err.to_string().contains("DOPPIO_ALLOW_PRIVATE_NETWORK"));
    }
}
