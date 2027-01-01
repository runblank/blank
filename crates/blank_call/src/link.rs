//! One end of the connection with Meta: WebRTC with nothing but sound in it.
//!
//! Meta waits at a public address and never looks for this computer, so this computer always
//! begins. That works behind a router too, and needs no servers in between.

use std::{
    sync::{
        Arc,
        atomic::AtomicBool,
        mpsc::{Receiver, RecvTimeoutError, Sender},
    },
    time::{Duration, Instant},
};

use str0m::{
    Candidate, Event, IceConnectionState, Input, Output, Rtc, RtcConfig, RtcError,
    change::SdpOffer,
    crypto::from_feature_flags,
    format::Codec,
    media::{Mid, Pt},
    net::{Protocol, Receive},
    rtp::{RtpPacket, RtpWrite, SeqNo},
};

use crate::{
    connection::{Asked, Told},
    incoming::Packet,
    line::{Came, Line, lines_to},
};

/// How long connecting may take once both sides know of each other.
const CONNECTING: Duration = Duration::from_secs(20);

/// How long a connection that broke off may take to come back.
const COMING_BACK: Duration = Duration::from_secs(10);

/// How often the two times above are looked at.
const LOOK: Duration = Duration::from_millis(500);

/// One end of the connection, on its thread.
pub struct Link {
    rtc: Rtc,
    lines: Vec<Line>,
    asks: Sender<Asked>,
    over: Arc<AtomicBool>,
    mid: Option<Mid>,
    /// The next piece of this person's voice.
    number: SeqNo,
    /// Until when it has to be connected, unless it is.
    until: Option<Instant>,
}

impl Link {
    /// Prepares a connection for Meta's `offer`. `asks` is where the packets that come in are
    /// handed to, until it is `over`.
    pub fn new(
        theirs: &str,
        asks: Sender<Asked>,
        over: Arc<AtomicBool>,
        told: &mut dyn FnMut(Told),
    ) -> Result<Self, RtcError> {
        let rtc = RtcConfig::new()
            .set_crypto_provider(Arc::new(from_feature_flags()))
            .clear_codecs()
            .enable_opus(true, false)
            .set_rtp_mode(true)
            .build(Instant::now());
        let mut link = Self {
            rtc,
            lines: Vec::new(),
            asks,
            over,
            mid: None,
            number: SeqNo::from(1),
            until: None,
        };
        // Meta leaves open who begins the handshake, and expects this computer to.
        let asked = theirs.replace("a=setup:actpass", "a=setup:passive");
        let offer = SdpOffer::from_sdp_string(&asked)?;
        let ours = link.rtc.sdp_api().accept_offer(offer)?.to_sdp_string();
        link.reach(theirs);
        told(Told::Ours(ours));
        Ok(link)
    }

    /// Opens the lines to where Meta waits. Where this computer is stays out of what it says
    /// of its sound: Meta finds out from the first packet.
    fn reach(&mut self, theirs: &str) {
        for line in lines_to(theirs) {
            let asks = self.asks.clone();
            let take = move |came| asks.send(Asked::Take(came)).is_ok();
            let listens = line.listen(self.over.clone(), take);
            let here = Candidate::host(line.here, Protocol::Udp);
            if let (Ok(()), Ok(here)) = (listens, here) {
                self.rtc.add_local_candidate(here);
                self.lines.push(line);
            }
        }
        self.until = Some(Instant::now() + CONNECTING);
    }

    /// Does what it is asked until the call is over, and tells what happens.
    pub fn run(&mut self, asked: &Receiver<Asked>, told: &mut dyn FnMut(Told)) {
        loop {
            let late = self.until.is_some_and(|until| until < Instant::now());
            let next = self.send_out(told);
            let next = match next {
                Ok(next) if self.rtc.is_alive() && !late => next,
                next => {
                    if let Err(error) = next {
                        tracing::warn!(%error, "a call broke off");
                    }
                    told(Told::Lost);
                    return;
                }
            };
            let wait = next.saturating_duration_since(Instant::now()).min(LOOK);
            let done = match asked.recv_timeout(wait) {
                Ok(Asked::Close) | Err(RecvTimeoutError::Disconnected) => {
                    self.rtc.close().ok();
                    // What is still to be said, such as goodbye.
                    self.send_out(&mut |_| {}).ok();
                    return;
                }
                Ok(Asked::Take(came)) => self.take(&came),
                Ok(Asked::Say(voice, time)) => {
                    self.say(voice, time);
                    Ok(())
                }
                Err(RecvTimeoutError::Timeout) => {
                    self.rtc.handle_input(Input::Timeout(Instant::now()))
                }
            };
            if let Err(error) = done {
                // A packet that makes no sense can come from anybody.
                tracing::debug!(%error, "something in a call was left out");
            }
        }
    }

    /// Sends everything that is due, tells what happened, and gives when to look again.
    fn send_out(&mut self, told: &mut dyn FnMut(Told)) -> Result<Instant, RtcError> {
        loop {
            match self.rtc.poll_output()? {
                Output::Timeout(next) => return Ok(next),
                Output::Transmit(packet) => {
                    let mut lines = self.lines.iter();
                    if let Some(line) = lines.find(|line| line.here == packet.source) {
                        line.send(&packet.contents, packet.destination);
                    }
                }
                Output::Event(event) => self.happened(event, told),
            }
        }
    }

    fn happened(&mut self, event: Event, told: &mut dyn FnMut(Told)) {
        match event {
            Event::MediaAdded(added) => self.mid = Some(added.mid),
            Event::Connected => {
                self.until = None;
                told(Told::Connected);
            }
            Event::IceConnectionStateChange(state) => match state {
                IceConnectionState::Disconnected => {
                    self.until.get_or_insert(Instant::now() + COMING_BACK);
                }
                IceConnectionState::Connected | IceConnectionState::Completed
                    if self.rtc.is_connected() =>
                {
                    self.until = None;
                }
                _ => {}
            },
            Event::RtpPacket(packet) if Some(packet.header.payload_type) == self.opus() => {
                told(Told::Heard(heard(&packet)));
            }
            _ => {}
        }
    }

    /// The sign that Opus goes by in this call.
    fn opus(&self) -> Option<Pt> {
        let known = self.rtc.codec_config();
        let opus = known.find(|params| params.spec().codec == Codec::Opus);
        opus.map(|params| params.pt())
    }

    fn take(&mut self, came: &Came) -> Result<(), RtcError> {
        let packet = Receive::new(Protocol::Udp, came.from, came.here, &came.bytes)?;
        self.rtc
            .handle_input(Input::Receive(Instant::now(), packet))
    }

    fn say(&mut self, voice: Vec<u8>, time: u32) {
        let (Some(mid), Some(opus)) = (self.mid, self.opus()) else {
            return;
        };
        if !self.rtc.is_connected() {
            return;
        }
        let number = self.number.inc();
        if let Some(stream) = self.rtc.direct_api().stream_tx_by_mid(mid, None) {
            stream.write_rtp(RtpWrite::new(opus, number, time, Instant::now(), voice));
        }
    }
}

fn heard(packet: &RtpPacket) -> Packet {
    Packet {
        time: packet.time.numer(),
        bytes: packet.payload.clone(),
    }
}
