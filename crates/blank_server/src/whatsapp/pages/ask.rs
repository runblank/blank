//! Asks the web for a page or a picture. Somebody else says which, so nothing is asked that only
//! this computer or its network can reach: every name is looked up here first, on every step of
//! the way, and only what was looked at is connected to.

use std::{
    future::ready,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
    sync::Arc,
};

use reqwest::{
    Client, Response, Url,
    dns::{Addrs, Name, Resolve, Resolving},
    header,
    redirect::Policy,
};
use tokio::net::lookup_host;

/// How often an answer may send Blank on to another address.
const MOST_MOVES: usize = 3;

/// The most bytes of a page that are read. What it says of itself stands at its start.
const MOST_PAGE: usize = 512 * 1024;

/// The most bytes a picture may have.
const MOST_PICTURE: usize = 2 * 1024 * 1024;

/// What Blank calls itself. Some websites answer nobody without a name.
const NAME: &str = "Mozilla/5.0 (compatible; Blank)";

/// The start of a page, and the address where it was in the end.
pub(super) async fn page(address: Url) -> Option<(Url, Vec<u8>)> {
    let (at, mut answer) = follow(address).await?;
    let kind = answer.headers().get(header::CONTENT_TYPE);
    let kind = kind.and_then(|kind| kind.to_str().ok()).unwrap_or_default();
    if !kind.to_ascii_lowercase().contains("html") {
        return None;
    }
    let mut bytes = Vec::new();
    while bytes.len() < MOST_PAGE {
        let Some(part) = answer.chunk().await.ok()? else {
            break;
        };
        bytes.extend_from_slice(&part);
    }
    bytes.truncate(MOST_PAGE);
    Some((at, bytes))
}

/// A whole picture, when it isn't too large.
pub(super) async fn picture(address: Url) -> Option<Vec<u8>> {
    let (_, mut answer) = follow(address).await?;
    let mut bytes = Vec::new();
    while let Some(part) = answer.chunk().await.ok()? {
        bytes.extend_from_slice(&part);
        if bytes.len() > MOST_PICTURE {
            return None;
        }
    }
    Some(bytes)
}

/// Asks an address, and the ones it sends Blank on to.
async fn follow(address: Url) -> Option<(Url, Response)> {
    let mut at = address;
    for _ in 0..=MOST_MOVES {
        let answer = ask(&at).await?;
        if answer.status().is_success() {
            return Some((at, answer));
        }
        if !answer.status().is_redirection() {
            return None;
        }
        let moved = answer.headers().get(header::LOCATION)?;
        at = at.join(moved.to_str().ok()?).ok()?;
    }
    None
}

/// Asks one address, and goes nowhere else.
async fn ask(address: &Url) -> Option<Response> {
    if !is_plain(address) {
        return None;
    }
    let host = address.host_str()?.trim_matches(['[', ']']);
    let found = lookup_host((host, address.port_or_known_default()?)).await;
    let found: Vec<SocketAddr> = found.ok()?.collect();
    let anybody = |at: &SocketAddr| is_public(at.ip()) && !is_here(*at);
    if found.is_empty() || !found.iter().all(anybody) {
        return None;
    }
    // A proxy would look the name up again, and an address of its own.
    let http = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .referer(false)
        .user_agent(NAME)
        .dns_resolver(Arc::new(Only(found)))
        .build();
    http.ok()?.get(address.clone()).send().await.ok()
}

/// Whether an address is one of a website: `http` or `https`, on the usual port and without a
/// name to sign in with.
fn is_plain(address: &Url) -> bool {
    matches!(address.scheme(), "http" | "https")
        && address.port().is_none()
        && address.username().is_empty()
        && address.password().is_none()
}

/// Gives what was looked up before, whatever the name.
struct Only(Vec<SocketAddr>);

impl Resolve for Only {
    fn resolve(&self, _: Name) -> Resolving {
        let found: Addrs = Box::new(self.0.clone().into_iter());
        Box::pin(ready(Ok(found)))
    }
}

/// Whether it is an address of this computer, which then talks to itself. Nothing is sent to
/// find out.
fn is_here(at: SocketAddr) -> bool {
    let any: IpAddr = match at {
        SocketAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
        SocketAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
    };
    let from = UdpSocket::bind((any, 0)).and_then(|socket| {
        socket.connect(at)?;
        socket.local_addr()
    });
    from.is_ok_and(|from| from.ip() == at.ip())
}

/// Whether an address is one on the internet that anybody reaches: not of this computer, of a
/// network in a house or an office, or one that is kept for something else.
fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    let kept = match (a, b, c) {
        // Between a provider and its customers.
        (100, 64..=127, _) => true,
        (192, 0, 0) | (192, 88, 99) => true,
        // For measuring networks.
        (198, 18 | 19, _) => true,
        // This network, and everything from the addresses of groups on.
        (0 | 224.., _, _) => true,
        _ => false,
    };
    !(kept || ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_documentation())
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let [a, b, c, d, e, f, g, h] = ip.segments();
    let inside = || {
        let [[i, j], [k, l]] = [g.to_be_bytes(), h.to_be_bytes()];
        is_public_v4(Ipv4Addr::new(i, j, k, l))
    };
    match (a, b) {
        // One of the older kind, as it is or as a network without those passes it on.
        (0, 0) if (c, d, e, f) == (0, 0, 0, 0xffff) => inside(),
        (0x64, 0xff9b) if (c, d, e, f) == (0, 0, 0, 0) => inside(),
        // Ways through other networks, and what is only written in books.
        (0x2001, 0..=0x1ff | 0xdb8) | (0x2002, _) | (0x3fff, 0..=0xfff) => false,
        _ => (0x2000..=0x3fff).contains(&a),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_anybody_reaches_is_asked() {
        let public = |ip: &str| is_public(ip.parse().unwrap());
        for ip in [
            "93.184.215.14",
            "100.63.0.1",
            "172.32.0.1",
            "2606:4700::6810:84e5",
            "::ffff:93.184.215.14",
            "64:ff9b::5db8:d70e",
        ] {
            assert!(public(ip), "{ip}");
        }
        for ip in [
            "0.0.0.0",
            "10.1.2.3",
            "100.64.0.1",
            "127.0.0.1",
            "127.8.8.8",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "198.18.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::7f00:1",
            "::ffff:10.1.2.3",
            "::ffff:169.254.169.254",
            "64:ff9b::7f00:1",
            "64:ff9b:1::1",
            "2002:7f00:1::",
            "2001::1",
            "fd00:ec2::254",
            "fe80::1",
            "ff02::1",
        ] {
            assert!(!public(ip), "{ip}");
        }

        let plain = |address: &str| is_plain(&Url::parse(address).unwrap());
        assert!(plain("https://example.com/white?a=1") && plain("http://example.com:80/"));
        for address in [
            "ftp://example.com/",
            "file:///etc/passwd",
            "https://example.com:8443/",
            "https://example.com@10.0.0.1/",
        ] {
            assert!(!plain(address), "{address}");
        }
        // However an address is written, it is the same one.
        for address in ["http://127.1/", "http://0x7f.0.0.1/", "http://2130706433/"] {
            let address = Url::parse(address).unwrap();
            assert_eq!(address.host_str(), Some("127.0.0.1"));
        }
        assert!(is_here(([127, 0, 0, 1], 80).into()));
    }
}
