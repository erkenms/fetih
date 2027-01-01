//! A browser's connection: a WebSocket, which carries what another client's socket does. The
//! tunnel or a proxy on this machine has taken HTTPS off it, so only this machine is heard.
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::IpAddr;

use anyhow::{Context, Result, ensure};

/// How long a request's head may be.
const HEAD: u64 = 16 << 10;
/// The key of every WebSocket (RFC 6455).
const KEY: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
/// How many frames in a row may bring nothing. `web/play-socket.js` sends one each 45 s, so a player
/// who does nothing else leaves after half an hour.
const EMPTY: u32 = 40;

/// Opens the WebSocket that a browser asks `r` for, and tells whose address Cloudflare names.
pub fn accept<R: Read, W: Write>(r: R, mut w: W) -> Result<(Reader<R>, Option<IpAddr>)> {
    let mut r = BufReader::new(r);
    let (mut key, mut ip, mut line) = (None, None, String::new());
    let mut head = (&mut r).take(HEAD);
    loop {
        line.clear();
        ensure!(head.read_line(&mut line)? > 0, "no WebSocket asked for");
        if line.trim_end().is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        match name.to_ascii_lowercase().as_str() {
            "sec-websocket-key" => key = Some(value.trim().to_owned()),
            "cf-connecting-ip" => ip = value.trim().parse().ok(),
            _ => {}
        }
    }
    let key = key.context("no WebSocket asked for")?;
    let sha1 = &ring::digest::SHA1_FOR_LEGACY_USE_ONLY;
    let accept = base64(ring::digest::digest(sha1, (key + KEY).as_bytes()).as_ref());
    write!(
        w,
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    )?;
    let reader = Reader {
        inner: r,
        left: 0,
        mask: [0; 4],
        at: 0,
        empty: 0,
    };
    Ok((reader, ip))
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let n = (0..3).fold(0, |n, i| n << 8 | three.get(i).map_or(0, |&b| u32::from(b)));
        for i in 0..4 {
            let letter = LETTERS[(n >> (18 - 6 * i) & 63) as usize];
            out.push(if i > three.len() { '=' } else { letter.into() });
        }
    }
    out
}

pub struct Reader<R> {
    inner: BufReader<R>,
    /// Bytes of the frame still to come, its mask, and how many of it came.
    left: u64,
    mask: [u8; 4],
    at: usize,
    /// How many frames brought nothing since the last that did.
    empty: u32,
}

impl<R: Read> Reader<R> {
    pub fn get_mut(&mut self) -> &mut R {
        self.inner.get_mut()
    }

    fn take<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut bytes = [0; N];
        self.inner.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    /// Begins the next frame that brings bytes; false once the browser closes.
    fn next(&mut self) -> io::Result<bool> {
        let bad = || io::Error::new(io::ErrorKind::InvalidData, "bad WebSocket frame");
        while self.left == 0 {
            let [kind, size] = self.take()?;
            let (kind, masked) = (kind & 15, size & 128 != 0);
            self.left = match size & 127 {
                126 => u16::from_be_bytes(self.take()?).into(),
                127 => u64::from_be_bytes(self.take()?),
                size => size.into(),
            };
            if !masked {
                return Err(bad());
            }
            (self.mask, self.at) = (self.take()?, 0);
            match kind {
                0 | 2 => {}
                8 => return Ok(false),
                // A ping or its answer, which no browser sends of itself.
                9 | 10 if self.left < 126 => {
                    io::copy(&mut (&mut self.inner).take(self.left), &mut io::sink())?;
                    self.left = 0;
                }
                _ => return Err(bad()),
            }
            self.empty = if self.left == 0 { self.empty + 1 } else { 0 };
            if self.empty > EMPTY {
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
        Ok(true)
    }
}

impl<R: Read> Read for Reader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || !self.next()? {
            return Ok(0);
        }
        let most = buf.len().min(self.left.try_into().unwrap_or(usize::MAX));
        let n = self.inner.read(&mut buf[..most])?;
        for b in &mut buf[..n] {
            *b ^= self.mask[self.at % 4];
            self.at += 1;
        }
        self.left -= n as u64;
        Ok(n)
    }
}

/// Sends each write as a frame.
pub struct Writer<W>(pub W);

impl<W: Write> Write for Writer<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut frame = vec![0x82];
        match buf.len() {
            n @ ..126 => frame.push(n as u8),
            n if n <= 0xffff => {
                frame.push(126);
                frame.extend((n as u16).to_be_bytes());
            }
            n => {
                frame.push(127);
                frame.extend((n as u64).to_be_bytes());
            }
        }
        frame.extend_from_slice(buf);
        self.0.write_all(&frame)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_is_answered_and_its_frames_are_read_and_written() {
        // The key and its answer are the example of RFC 6455.
        let mut said = b"GET / HTTP/1.1\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
            CF-Connecting-IP: 192.0.2.7\r\n\r\n"
            .to_vec();
        let mask = [1, 2, 3, 4];
        for (kind, body) in [
            (2, vec![7; 5]),
            (9, vec![1]),
            (2, vec![9; 300]),
            (8, vec![]),
        ] {
            said.push(0x80 | kind);
            match body.len() {
                n @ ..126 => said.push(0x80 | n as u8),
                n => {
                    said.push(0x80 | 126);
                    said.extend((n as u16).to_be_bytes());
                }
            }
            said.extend(mask);
            said.extend(body.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m));
        }
        let mut answer = Vec::new();
        let (mut r, ip) = accept(&said[..], &mut answer).unwrap();
        assert_eq!(ip, Some("192.0.2.7".parse().unwrap()));
        assert!(String::from_utf8_lossy(&answer).contains("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="));
        let mut heard = Vec::new();
        r.read_to_end(&mut heard).unwrap();
        assert_eq!(heard, [vec![7; 5], vec![9; 300]].concat());

        let mut sent = Vec::new();
        Writer(&mut sent).write_all(&[5; 200]).unwrap();
        assert_eq!(sent[..4], [0x82, 126, 0, 200]);
    }
}
