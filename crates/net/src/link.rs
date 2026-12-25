//! Encrypted, mutually authenticated game connection: ephemeral X25519 bound to the HTTPS
//! login ticket, then ChaCha20-Poly1305 framed records.
//!
//! Wire layout:
//! - Client hello (68 bytes): `MAGIC[4] || client_pub[32] || ticket_id[32]`
//! - Server hello: `[0]` (ticket unknown/expired) or `[1] || server_pub[32] || server_auth[32]`
//! - Records: `plain_len: u16 LE (1..=16384) || ciphertext[plain_len] || poly1305_tag[16]`

use std::fmt;
use std::io::{self, Read, Write};

#[derive(Debug)]
pub enum ConnectError {
    Refused,
    BadHandshake,
    Io(io::Error),
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused => f.write_str("ticket refused"),
            Self::BadHandshake => f.write_str("bad handshake"),
            Self::Io(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ConnectError {}

impl From<io::Error> for ConnectError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::*;
    use std::io::BufReader;
    use ring::aead::{
        Aad, BoundKey, CHACHA20_POLY1305, NONCE_LEN, Nonce, NonceSequence, OpeningKey, SealingKey,
        UnboundKey,
    };
    use ring::agreement::{self, EphemeralPrivateKey, UnparsedPublicKey, X25519};
    use ring::digest::{Context, SHA256};
    use ring::error::Unspecified;
    use ring::hkdf::{self, HKDF_SHA256, KeyType};
    use ring::hmac::{self, HMAC_SHA256};
    use ring::rand::SystemRandom;

    const MAGIC: [u8; 4] = *b"FT01";
    const REFUSED: u8 = 0;
    const OK: u8 = 1;
    const MAX_CHUNK: usize = 16 * 1024;
    const TAG_LEN: usize = 16;

    fn hash_with(domain: &[u8], ticket: &str) -> [u8; 32] {
        let mut ctx = Context::new(&SHA256);
        ctx.update(domain);
        ctx.update(ticket.as_bytes());
        ctx.finish().as_ref().try_into().unwrap()
    }

    /// Public lookup identifier sent in the client hello; reveals nothing about [`ticket_key`].
    pub fn ticket_id(ticket: &str) -> [u8; 32] {
        hash_with(b"fetih-ticket-id\0", ticket)
    }

    /// Secret key shared through HTTPS and SQLite; never sent on the wire.
    pub fn ticket_key(ticket: &str) -> [u8; 32] {
        hash_with(b"fetih-ticket-key\0", ticket)
    }

    struct KeyLen(usize);

    impl KeyType for KeyLen {
        fn len(&self) -> usize {
            self.0
        }
    }

    struct Counter(u64);

    impl NonceSequence for Counter {
        fn advance(&mut self) -> Result<Nonce, Unspecified> {
            let n = self.0;
            self.0 = n.checked_add(1).ok_or(Unspecified)?;
            let mut bytes = [0u8; NONCE_LEN];
            bytes[4..].copy_from_slice(&n.to_le_bytes());
            Ok(Nonce::assume_unique_for_key(bytes))
        }
    }

    fn transcript(c_pub: &[u8; 32], s_pub: &[u8; 32], id: &[u8; 32]) -> [u8; 4 + 32 + 32 + 32] {
        let mut out = [0u8; 4 + 32 + 32 + 32];
        out[..4].copy_from_slice(&MAGIC);
        out[4..36].copy_from_slice(c_pub);
        out[36..68].copy_from_slice(s_pub);
        out[68..100].copy_from_slice(id);
        out
    }

    fn derive(
        salt: &[u8],
        dh: &[u8],
        psk: &[u8; 32],
    ) -> Result<([u8; 32], [u8; 32], hmac::Key), Unspecified> {
        let mut ikm = [0u8; 64];
        if dh.len() != 32 {
            return Err(Unspecified);
        }
        ikm[..32].copy_from_slice(dh);
        ikm[32..].copy_from_slice(psk);

        let prk = hkdf::Salt::new(HKDF_SHA256, salt).extract(&ikm);
        ikm.fill(0);

        let expand = |info: &[u8]| -> Result<[u8; 32], Unspecified> {
            let mut out = [0u8; 32];
            prk.expand(&[info], KeyLen(32))?.fill(&mut out)?;
            Ok(out)
        };
        let mut auth = expand(b"server")?;
        let auth_key = hmac::Key::new(HMAC_SHA256, &auth);
        auth.fill(0);
        Ok((expand(b"c2s")?, expand(b"s2c")?, auth_key))
    }

    fn opening(mut key: [u8; 32]) -> OpeningKey<Counter> {
        let unbound = UnboundKey::new(&CHACHA20_POLY1305, &key).expect("32-byte key");
        key.fill(0);
        OpeningKey::new(unbound, Counter(0))
    }

    fn sealing(mut key: [u8; 32]) -> SealingKey<Counter> {
        let unbound = UnboundKey::new(&CHACHA20_POLY1305, &key).expect("32-byte key");
        key.fill(0);
        SealingKey::new(unbound, Counter(0))
    }

    pub struct Reader<R> {
        inner: BufReader<R>,
        key: OpeningKey<Counter>,
        plain: Vec<u8>,
        pos: usize,
        broken: bool,
    }

    impl<R: Read> Reader<R> {
        fn new(inner: BufReader<R>, key: [u8; 32]) -> Self {
            Self {
                inner,
                key: opening(key),
                plain: Vec::new(),
                pos: 0,
                broken: false,
            }
        }

        pub fn get_mut(&mut self) -> &mut R {
            self.inner.get_mut()
        }
    }

    fn read_header(r: &mut impl Read) -> io::Result<Option<[u8; 2]>> {
        let mut buf = [0u8; 2];
        let mut got = 0;
        while got < 2 {
            match r.read(&mut buf[got..]) {
                Ok(0) if got == 0 => return Ok(None),
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => got += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(Some(buf))
    }

    impl<R: Read> Read for Reader<R> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.broken {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "broken stream"));
            }
            if buf.is_empty() {
                return Ok(0);
            }
            if self.pos < self.plain.len() {
                let n = buf.len().min(self.plain.len() - self.pos);
                buf[..n].copy_from_slice(&self.plain[self.pos..self.pos + n]);
                self.pos += n;
                return Ok(n);
            }
            let Some(len_bytes) = read_header(&mut self.inner)? else {
                return Ok(0);
            };
            let len = usize::from(u16::from_le_bytes(len_bytes));
            if len == 0 || len > MAX_CHUNK {
                self.plain.clear();
                self.pos = 0;
                self.broken = true;
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "bad frame length",
                ));
            }
            self.plain.resize(len + TAG_LEN, 0);
            if let Err(e) = self.inner.read_exact(&mut self.plain) {
                self.plain.clear();
                self.pos = 0;
                self.broken = true;
                return Err(e);
            }
            let opened = match self
                .key
                .open_in_place(Aad::from(&len_bytes), &mut self.plain)
            {
                Ok(plain) => plain.len(),
                Err(_) => {
                    self.plain.clear();
                    self.pos = 0;
                    self.broken = true;
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "bad frame"));
                }
            };
            self.plain.truncate(opened);
            let n = buf.len().min(self.plain.len());
            buf[..n].copy_from_slice(&self.plain[..n]);
            self.pos = n;
            Ok(n)
        }
    }

    pub struct Writer<W> {
        inner: W,
        key: SealingKey<Counter>,
        buf: Vec<u8>,
        broken: bool,
    }

    impl<W> Writer<W> {
        fn new(inner: W, key: [u8; 32]) -> Self {
            Self {
                inner,
                key: sealing(key),
                buf: Vec::new(),
                broken: false,
            }
        }

        pub fn get_ref(&self) -> &W {
            &self.inner
        }

        pub fn into_inner(self) -> W {
            self.inner
        }
    }

    impl<W: Write> Write for Writer<W> {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.broken {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            if buf.is_empty() {
                return Ok(0);
            }
            let chunk = &buf[..buf.len().min(MAX_CHUNK)];
            let len_bytes = (chunk.len() as u16).to_le_bytes();
            self.buf.clear();
            self.buf.reserve(2 + chunk.len() + TAG_LEN);
            self.buf.extend_from_slice(&len_bytes);
            self.buf.extend_from_slice(chunk);
            let tag = match self
                .key
                .seal_in_place_separate_tag(Aad::from(&len_bytes), &mut self.buf[2..])
            {
                Ok(tag) => tag,
                Err(_) => {
                    self.broken = true;
                    return Err(io::Error::other("seal failed"));
                }
            };
            self.buf.extend_from_slice(tag.as_ref());
            if let Err(e) = self.inner.write_all(&self.buf) {
                self.broken = true;
                return Err(e);
            }
            Ok(chunk.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            self.inner.flush()
        }
    }

    /// Client side of the handshake: authenticates the server with `ticket` before returning.
    pub fn connect<R: Read, W: Write>(
        r: R,
        mut w: W,
        ticket: &str,
    ) -> Result<(Reader<R>, Writer<W>), ConnectError> {
        let mut r = BufReader::new(r);
        let rng = SystemRandom::new();
        let priv_key =
            EphemeralPrivateKey::generate(&X25519, &rng).map_err(|_| ConnectError::BadHandshake)?;
        let c_pub: [u8; 32] = priv_key
            .compute_public_key()
            .map_err(|_| ConnectError::BadHandshake)?
            .as_ref()
            .try_into()
            .map_err(|_| ConnectError::BadHandshake)?;
        let id = ticket_id(ticket);
        let psk = ticket_key(ticket);

        let mut hello = [0u8; 4 + 32 + 32];
        hello[..4].copy_from_slice(&MAGIC);
        hello[4..36].copy_from_slice(&c_pub);
        hello[36..68].copy_from_slice(&id);
        w.write_all(&hello)?;
        w.flush()?;

        let mut status = [0u8; 1];
        r.read_exact(&mut status)?;
        if status[0] == REFUSED {
            return Err(ConnectError::Refused);
        }
        if status[0] != OK {
            return Err(ConnectError::BadHandshake);
        }
        let mut reply = [0u8; 64];
        r.read_exact(&mut reply)?;
        let s_pub: [u8; 32] = reply[..32].try_into().unwrap();
        let got_auth = &reply[32..64];

        let salt = transcript(&c_pub, &s_pub, &id);
        let peer = UnparsedPublicKey::new(&X25519, &s_pub);
        let (c2s, s2c, auth_key) =
            agreement::agree_ephemeral(priv_key, &peer, |dh| derive(&salt, dh, &psk))
                .map_err(|_| ConnectError::BadHandshake)?
                .map_err(|_| ConnectError::BadHandshake)?;
        hmac::verify(&auth_key, &salt, got_auth).map_err(|_| ConnectError::BadHandshake)?;

        Ok((Reader::new(r, s2c), Writer::new(w, c2s)))
    }

    /// Server side of the handshake: looks up the ticket's key without consuming it, returns
    /// `Ok(None)` when the ticket is unknown or expired, or when an unencrypted pre-encryption
    /// client sent a legacy `Up::Login` (which is told `game_outdated`).
    pub fn accept<R: Read, W: Write>(
        r: R,
        mut w: W,
        lookup: impl FnOnce(&[u8; 32]) -> io::Result<Option<[u8; 32]>>,
    ) -> io::Result<Option<(Reader<R>, Writer<W>, [u8; 32])>> {
        let mut r = BufReader::new(r);
        let mut magic = [0u8; 4];
        r.read_exact(&mut magic)?;
        if magic != MAGIC {
            // Pre-encryption clients send a plaintext `Up::Login` frame (variant 0) first.
            let len = usize::from(u16::from_le_bytes([magic[0], magic[1]]));
            if (2..=512).contains(&len) && magic[2] == 0 {
                let mut body = vec![0u8; len];
                body[..2].copy_from_slice(&magic[2..4]);
                if r.read_exact(&mut body[2..]).is_ok()
                    && matches!(
                        postcard::from_bytes::<crate::Up>(&body),
                        Ok(crate::Up::Login { .. })
                    )
                {
                    let _ = crate::send(&mut w, &crate::Down::Refused("game_outdated".into()))
                        .and_then(|()| w.flush());
                    return Ok(None);
                }
            }
            return Err(io::Error::new(io::ErrorKind::InvalidData, "bad handshake"));
        }
        let mut body = [0u8; 64];
        r.read_exact(&mut body)?;
        let c_pub: [u8; 32] = body[..32].try_into().unwrap();
        let id: [u8; 32] = body[32..64].try_into().unwrap();

        let Some(psk) = lookup(&id)? else {
            let _ = w.write_all(&[REFUSED]).and_then(|()| w.flush());
            return Ok(None);
        };

        let rng = SystemRandom::new();
        let priv_key = EphemeralPrivateKey::generate(&X25519, &rng)
            .map_err(|_| io::Error::other("keygen failed"))?;
        let s_pub: [u8; 32] = priv_key
            .compute_public_key()
            .map_err(|_| io::Error::other("pubkey failed"))?
            .as_ref()
            .try_into()
            .map_err(|_| io::Error::other("pubkey length"))?;

        let salt = transcript(&c_pub, &s_pub, &id);
        let peer = UnparsedPublicKey::new(&X25519, &c_pub);
        let (c2s, s2c, auth_key) =
            agreement::agree_ephemeral(priv_key, &peer, |dh| derive(&salt, dh, &psk))
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad peer key"))?
                .map_err(|_| io::Error::other("derive failed"))?;
        let auth = hmac::sign(&auth_key, &salt);

        let mut reply = [0u8; 1 + 32 + 32];
        reply[0] = OK;
        reply[1..33].copy_from_slice(&s_pub);
        reply[33..65].copy_from_slice(auth.as_ref());
        w.write_all(&reply)?;
        w.flush()?;

        Ok(Some((Reader::new(r, c2s), Writer::new(w, s2c), id)))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::net::{TcpListener, TcpStream};
        use std::thread;

        fn pair(
            ticket: &str,
        ) -> (
            (Reader<TcpStream>, Writer<TcpStream>),
            (Reader<TcpStream>, Writer<TcpStream>),
        ) {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let key = ticket_key(ticket);
            let expected = ticket_id(ticket);
            let server = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let (r, w, id) = accept(s.try_clone().unwrap(), s, |got| {
                    Ok((*got == expected).then_some(key))
                })
                .unwrap()
                .unwrap();
                assert_eq!(id, expected);
                (r, w)
            });
            let c = TcpStream::connect(addr).unwrap();
            let client = connect(c.try_clone().unwrap(), c, ticket).unwrap();
            (client, server.join().unwrap())
        }

        #[test]
        fn round_trip_and_large_messages_pass_intact() {
            let ((mut cr, mut cw), (mut sr, mut sw)) = pair("secret-ticket");
            let big = vec![0x5au8; 40_000];
            let big_send = big.clone();
            let t = thread::spawn(move || {
                cw.write_all(&big_send).unwrap();
                cw.flush().unwrap();
            });
            let mut got = vec![0u8; big.len()];
            sr.read_exact(&mut got).unwrap();
            t.join().unwrap();
            assert_eq!(got, big);

            sw.write_all(b"hello back").unwrap();
            sw.flush().unwrap();
            let mut reply = [0u8; 10];
            cr.read_exact(&mut reply).unwrap();
            assert_eq!(&reply, b"hello back");
        }

        #[test]
        fn wrong_ticket_or_tampered_server_hello_is_rejected() {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let server = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                assert!(
                    accept(s.try_clone().unwrap(), s, |_| Ok(None))
                        .unwrap()
                        .is_none()
                );
            });
            let c = TcpStream::connect(addr).unwrap();
            assert!(matches!(
                connect(c.try_clone().unwrap(), c, "bad"),
                Err(ConnectError::Refused)
            ));
            server.join().unwrap();

            // Active MITM with the wrong ticket key fails server authentication.
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let mitm = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let _ = accept(s.try_clone().unwrap(), s, |_| Ok(Some([0x11; 32])));
            });
            let c = TcpStream::connect(addr).unwrap();
            assert!(matches!(
                connect(c.try_clone().unwrap(), c, "real-ticket"),
                Err(ConnectError::BadHandshake)
            ));
            mitm.join().unwrap();
        }

        #[test]
        fn tampered_ciphertext_is_rejected() {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let key = ticket_key("flip");
            let server = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let (_r, mut w, _) = accept(s.try_clone().unwrap(), s, |_| Ok(Some(key)))
                    .unwrap()
                    .unwrap();
                w.write_all(b"important message").unwrap();
                w.flush().unwrap();
            });
            let mut raw = Vec::new();
            let mut c = TcpStream::connect(addr).unwrap();
            let (cr, _cw) =
                connect(c.try_clone().unwrap(), c.try_clone().unwrap(), "flip").unwrap();
            server.join().unwrap();
            c.read_to_end(&mut raw).unwrap();
            assert!(!raw.windows(9).any(|w| w == b"important"));
            raw[5] ^= 1;
            let mut bad = Reader {
                inner: BufReader::new(&raw[..]),
                key: cr.key,
                plain: Vec::new(),
                pos: 0,
                broken: false,
            };
            let mut out = [0u8; 17];
            assert_eq!(
                bad.read_exact(&mut out).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
            // A subsequent read stays failed and never returns partial unauthenticated bytes.
            assert_eq!(
                bad.read(&mut out).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }

        #[test]
        fn legacy_plaintext_login_receives_game_outdated() {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let server = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                assert!(
                    accept(s.try_clone().unwrap(), s, |_| unreachable!("no db lookup"))
                        .unwrap()
                        .is_none()
                );
            });
            let mut c = TcpStream::connect(addr).unwrap();
            crate::send(
                &mut c,
                &crate::Up::Login {
                    ticket: "legacy".into(),
                    build: 1,
                },
            )
            .unwrap();
            let reply: crate::Down = crate::recv(&mut c).unwrap();
            assert!(matches!(reply, crate::Down::Refused(why) if why == "game_outdated"));
            server.join().unwrap();
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use super::*;

    pub struct Reader<R>(R);

    impl<R> Reader<R> {
        pub fn get_mut(&mut self) -> &mut R {
            &mut self.0
        }
    }

    impl<R: Read> Read for Reader<R> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.0.read(buf)
        }
    }

    pub struct Writer<W>(W);

    impl<W> Writer<W> {
        pub fn get_ref(&self) -> &W {
            &self.0
        }

        pub fn into_inner(self) -> W {
            self.0
        }
    }

    impl<W: Write> Write for Writer<W> {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.write(buf)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.0.flush()
        }
    }

    pub fn connect<R, W>(_: R, _: W, _: &str) -> Result<(Reader<R>, Writer<W>), ConnectError> {
        Err(ConnectError::Io(io::Error::new(
            io::ErrorKind::Unsupported,
            "wasm",
        )))
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::{Reader, Writer, accept, connect, ticket_id, ticket_key};
#[cfg(target_arch = "wasm32")]
pub use wasm::{Reader, Writer, connect};
