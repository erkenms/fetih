//! HTTPS, which a browser wants of the game's server too.
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use anyhow::{Context, Result};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection};

/// A folder with a certificate, as Let's Encrypt's programs write it.
pub struct Certificate {
    dir: PathBuf,
    /// What was read of it, and when that was written.
    read: Mutex<Option<(SystemTime, Arc<ServerConfig>)>>,
}

impl Certificate {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            read: Mutex::default(),
        }
    }

    /// Read again once it is renewed, which is every two months.
    fn config(&self) -> Result<Arc<ServerConfig>> {
        let chain = self.dir.join("fullchain.pem");
        let name = || chain.display().to_string();
        let written = std::fs::metadata(&chain)
            .and_then(|m| m.modified())
            .with_context(name)?;
        let mut read = self.read.lock().unwrap();
        if let Some((at, config)) = &*read
            && *at == written
        {
            return Ok(config.clone());
        }
        let certs = CertificateDer::pem_file_iter(&chain)?.collect::<Result<_, _>>()?;
        let key = PrivateKeyDer::from_pem_file(self.dir.join("key.pem"))?;
        // It calls `ring` old; all our encryption is by it.
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        let config = ServerConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(certs, key)
            .with_context(name)?;
        let config = Arc::new(config);
        *read = Some((written, config.clone()));
        Ok(config)
    }

    /// Speaks HTTPS over `heard`, what comes from `stream`.
    pub fn accept<R: Read>(&self, heard: R, stream: &TcpStream) -> Result<(Reader<R>, Writer)> {
        let writer = Writer {
            tls: Arc::new(Mutex::new(ServerConnection::new(self.config()?)?)),
            stream: Arc::new(Mutex::new(stream.try_clone()?)),
        };
        let reader = Reader {
            inner: BufReader::new(heard),
            writer: writer.clone(),
        };
        Ok((reader, writer))
    }
}

pub struct Reader<R> {
    inner: BufReader<R>,
    /// For its part of the handshake.
    writer: Writer,
}

impl<R> Reader<R> {
    pub fn get_mut(&mut self) -> &mut R {
        self.inner.get_mut()
    }
}

impl<R: Read> Read for Reader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.writer.tls.lock().unwrap().reader().read(buf) {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                told => return told,
            }
            // Not locked here: the game speaks while this waits.
            let mut raw = self.inner.fill_buf()?;
            if raw.is_empty() {
                return Ok(0);
            }
            let mut tls = self.writer.tls.lock().unwrap();
            // Once a time: it takes no more while it has words that nobody has read.
            let n = tls.read_tls(&mut raw)?;
            let told = tls.process_new_packets();
            let answers = tls.wants_write();
            drop(tls);
            self.inner.consume(n);
            if answers {
                self.writer.write(&[])?;
            }
            told.map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        }
    }
}

#[derive(Clone)]
pub struct Writer {
    tls: Arc<Mutex<ServerConnection>>,
    /// Locked first, as what is encrypted must go in its order.
    stream: Arc<Mutex<TcpStream>>,
}

impl Write for Writer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut stream = self.stream.lock().unwrap();
        let mut tls = self.tls.lock().unwrap();
        let n = tls.writer().write(buf)?;
        let mut raw = Vec::new();
        while tls.wants_write() {
            tls.write_tls(&mut raw)?;
        }
        // Not locked here: a browser slow to listen is heard all the same.
        drop(tls);
        stream.write_all(&raw)?;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
