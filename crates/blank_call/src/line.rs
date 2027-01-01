//! The ways out of this computer to Meta: one socket for each kind of address it has.

use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

/// More than one packet ever holds.
const MOST_BYTES: usize = 2_000;

/// How long a socket waits for a packet before it looks whether the call is over.
const LOOK: Duration = Duration::from_millis(200);

/// A socket, and the address of this computer that it goes out from.
pub struct Line {
    socket: UdpSocket,
    pub here: SocketAddr,
}

/// One packet that came in.
pub struct Came {
    pub from: SocketAddr,
    pub here: SocketAddr,
    pub bytes: Vec<u8>,
}

/// Opens a line for the first address of each kind that Meta's words about its sound name.
/// An address that this computer has no way to is left out.
pub fn lines_to(theirs: &str) -> Vec<Line> {
    let all: Vec<SocketAddr> = theirs.lines().filter_map(address).collect();
    let first = |four: bool| all.iter().find(|address| address.is_ipv4() == four);
    let both = [first(true), first(false)].into_iter().flatten();
    both.filter_map(|address| Line::to(*address).ok()).collect()
}

/// The address in a line such as `a=candidate:1 1 udp 2113937151 192.0.2.1 3478 typ host`.
fn address(line: &str) -> Option<SocketAddr> {
    let mut words = line.strip_prefix("a=candidate:")?.split_whitespace();
    if !words.nth(2)?.eq_ignore_ascii_case("udp") {
        return None;
    }
    let ip: IpAddr = words.nth(1)?.parse().ok()?;
    Some(SocketAddr::new(ip, words.next()?.parse().ok()?))
}

impl Line {
    fn to(far: SocketAddr) -> io::Result<Self> {
        let any: IpAddr = match far {
            SocketAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
            SocketAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
        };
        // Connecting sends nothing. It only has the computer choose where it would go out.
        let way = UdpSocket::bind((any, 0))?;
        way.connect(far)?;
        // Not bound to that address, so that the call goes on when the network changes.
        let socket = UdpSocket::bind((any, 0))?;
        socket.set_read_timeout(Some(LOOK))?;
        let here = SocketAddr::new(way.local_addr()?.ip(), socket.local_addr()?.port());
        Ok(Self { socket, here })
    }

    /// Sends one packet. One that doesn't go out is lost, as any packet on its way can be.
    pub fn send(&self, bytes: &[u8], to: SocketAddr) {
        self.socket.send_to(bytes, to).ok();
    }

    /// Hands every packet that comes in to `came`, on a thread of its own, until the call is
    /// over or `came` says no.
    pub fn listen(
        &self,
        over: Arc<AtomicBool>,
        came: impl Fn(Came) -> bool + Send + 'static,
    ) -> io::Result<()> {
        let (socket, here) = (self.socket.try_clone()?, self.here);
        thread::Builder::new()
            .name("call line".into())
            .spawn(move || {
                let mut room = [0; MOST_BYTES];
                while !over.load(Ordering::Relaxed) {
                    match socket.recv_from(&mut room) {
                        Ok((size, from)) => {
                            let bytes = room[..size].to_vec();
                            if !came(Came { from, here, bytes }) {
                                return;
                            }
                        }
                        // Nothing came in time.
                        Err(error)
                            if matches!(
                                error.kind(),
                                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                            ) => {}
                        // Windows says here that an earlier packet didn't arrive.
                        Err(_) => thread::sleep(Duration::from_millis(5)),
                    }
                }
            })?;
        Ok(())
    }
}
