//! Finds a computer or TV by name.
//!
//! Names on the local network sometimes fail to resolve for a few seconds, so
//! the last address is kept. Whoever connects checks what answers there: the
//! TV by its certificate, the other computer by the shared key.
use crate::config;
use anyhow::{Context, Result, anyhow, ensure};
use std::fs;
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::time::Duration;

/// Connects to `host`, over IPv4 only: the TV listens on nothing else.
pub fn connect(host: &str, port: u16, timeout: Duration) -> Result<TcpStream> {
    let dir = config::dir()?.join("last-address");
    let mut last = Err(anyhow!("{host} has no address"));
    for ip in find(&dir, host, || resolve(host, port))? {
        let address = SocketAddr::new(ip, port);
        last = TcpStream::connect_timeout(&address, timeout)
            .with_context(|| format!("connecting to {address}"));
        if last.is_ok() {
            // Only what worked is worth keeping, and only when it changes.
            let file = dir.join(host);
            if fs::read_to_string(&file).ok() != Some(ip.to_string()) {
                let _ = config::private_dir(&dir)
                    .and_then(|()| config::write_private(&file, ip.to_string().as_bytes()));
            }
            break;
        }
    }
    last
}

fn resolve(host: &str, port: u16) -> Result<Vec<IpAddr>> {
    let found = (host, port)
        .to_socket_addrs()
        .with_context(|| format!("finding {host}"))?;
    Ok(found.map(|a| a.ip()).filter(IpAddr::is_ipv4).collect())
}

fn find(
    dir: &Path,
    host: &str,
    resolve: impl FnOnce() -> Result<Vec<IpAddr>>,
) -> Result<Vec<IpAddr>> {
    // It names a file below.
    ensure!(
        !host.contains(['/', '\\']) && !host.starts_with('.'),
        "{host} is not a name"
    );
    match resolve() {
        Ok(found) if !found.is_empty() => Ok(found),
        failed => match fs::read_to_string(dir.join(host)).map(|t| t.parse()) {
            Ok(Ok(ip)) => Ok(vec![ip]),
            _ => failed,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::bail;

    #[test]
    fn a_name_that_fails_falls_back_to_the_last_address() {
        let dir = std::env::temp_dir().join(format!("hubclip-address-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (old, new): (IpAddr, IpAddr) = ([192, 0, 2, 1].into(), [192, 0, 2, 2].into());
        assert!(find(&dir, "tv.local", || bail!("no answer")).is_err());
        fs::write(dir.join("tv.local"), old.to_string()).unwrap();
        assert_eq!(
            find(&dir, "tv.local", || bail!("no answer")).unwrap(),
            [old]
        );
        assert_eq!(find(&dir, "tv.local", || Ok(vec![])).unwrap(), [old]);
        assert_eq!(find(&dir, "tv.local", || Ok(vec![new])).unwrap(), [new]);
        assert!(find(&dir, "../tv-pairing", || Ok(vec![new])).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}
