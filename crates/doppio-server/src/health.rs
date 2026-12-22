//! `doppio health`, for a container health check.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use crate::config::Config;
use crate::store::backups_are_overdue;

/// True if the server this configuration describes answers its status endpoint and still manages
/// to make backups.
pub async fn check(config: &Config) -> bool {
    if backups_are_overdue(&config.backup_dir) {
        eprintln!("the newest backup is days old; the log says why");
        return false;
    }
    let mut addr: SocketAddr = config.listen;
    if addr.ip().is_unspecified() {
        addr.set_ip(IpAddr::V4(Ipv4Addr::LOCALHOST));
    }
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .no_proxy()
        .build()
    else {
        return false;
    };
    client
        .get(format!("http://{addr}/api/v1/status"))
        .send()
        .await
        .is_ok_and(|response| response.status().is_success())
}
