//! Controls an LG webOS TV over the local network.
use crate::address;
use crate::screen::Switched;
use anyhow::{Context, Result, anyhow, bail};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tungstenite::{Message, WebSocket};

const PORT: u16 = 3001;
const TIMEOUT: Duration = Duration::from_secs(3);

/// The TV's certificate is self-signed, so it is pinned when pairing.
#[derive(Debug)]
struct Pin {
    expected: Option<String>,
    seen: Mutex<Option<String>>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Pin {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let print: String = Sha256::digest(cert)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if self.expected.as_ref().is_some_and(|e| *e != print) {
            return Err(rustls::Error::General(
                "the TV's certificate changed; pair again".into(),
            ));
        }
        *self.seen.lock().unwrap() = Some(print);
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// What pairing gives; both parts are needed to connect again.
pub struct Pairing {
    pub key: String,
    pub certificate: String,
}

pub struct Tv {
    ws: WebSocket<StreamOwned<ClientConnection, TcpStream>>,
    next_id: u32,
}

impl Tv {
    /// Connects and registers. Without a pairing the TV asks its viewer to
    /// allow it, and this waits up to `prompt_wait` for the answer.
    pub fn connect(
        host: &str,
        pairing: Option<&Pairing>,
        prompt_wait: Duration,
    ) -> Result<(Self, Pairing)> {
        let tcp = address::connect(host, PORT, TIMEOUT)?;
        tcp.set_nodelay(true)?;
        tcp.set_read_timeout(Some(TIMEOUT))?;
        tcp.set_write_timeout(Some(TIMEOUT))?;

        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let pin = Arc::new(Pin {
            expected: pairing.map(|p| p.certificate.clone()),
            seen: Mutex::new(None),
            provider: provider.clone(),
        });
        let config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()?
            .dangerous()
            .with_custom_certificate_verifier(pin.clone())
            .with_no_client_auth();
        let name = ServerName::try_from("lgtv.local")?;
        let tls = StreamOwned::new(ClientConnection::new(Arc::new(config), name)?, tcp);
        let (ws, _) = tungstenite::client(format!("wss://{host}:{PORT}/"), tls)
            .map_err(|e| anyhow!("opening the TV's control channel: {e}"))?;
        let mut tv = Self { ws, next_id: 0 };

        let mut payload = json!({
            "forcePairing": false,
            "pairingType": "PROMPT",
            "manifest": {
                "manifestVersion": 1,
                "appVersion": "1.0",
                "permissions": [
                    "LAUNCH", "CONTROL_INPUT_TV", "READ_INPUT_DEVICE_LIST",
                    "READ_RUNNING_APPS", "READ_APP_STATUS"
                ]
            }
        });
        if let Some(p) = pairing {
            payload["client-key"] = json!(p.key);
        }
        tv.send(&json!({"type": "register", "id": "register", "payload": payload}))?;
        let key = loop {
            let m = tv.receive("register")?;
            match m["type"].as_str() {
                Some("registered") => break m["payload"]["client-key"].as_str().map(str::to_owned),
                Some("error") => bail!("the TV refused: {}", m["error"]),
                // A pairing the TV no longer knows must not raise a prompt.
                _ if pairing.is_some() => bail!("the TV forgot this computer; pair again"),
                _ => tv.ws.get_ref().sock.set_read_timeout(Some(prompt_wait))?,
            }
        };
        tv.ws.get_ref().sock.set_read_timeout(Some(TIMEOUT))?;
        let certificate = pin
            .seen
            .lock()
            .unwrap()
            .clone()
            .context("the TV sent no certificate")?;
        Ok((
            tv,
            Pairing {
                key: key.context("the TV sent no key")?,
                certificate,
            },
        ))
    }

    fn send(&mut self, v: &Value) -> Result<()> {
        Ok(self.ws.send(Message::text(v.to_string()))?)
    }

    fn receive(&mut self, id: &str) -> Result<Value> {
        loop {
            if let Message::Text(t) = self.ws.read().context("waiting for the TV")? {
                let v: Value = serde_json::from_str(&t)?;
                if v["id"] == id {
                    return Ok(v);
                }
            }
        }
    }

    fn request(&mut self, uri: &str, payload: Value) -> Result<Value> {
        self.next_id += 1;
        let id = format!("request-{}", self.next_id);
        self.send(&json!({"type": "request", "id": id, "uri": format!("ssap://{uri}"), "payload": payload}))?;
        let mut m = self.receive(&id)?;
        if m["type"] == "error" || m["payload"]["returnValue"] == false {
            bail!(
                "{uri}: {}",
                if m["error"].is_null() {
                    &m["payload"]
                } else {
                    &m["error"]
                }
            );
        }
        Ok(m["payload"].take())
    }

    /// The app on screen. HDMI inputs are apps too; in standby there is none.
    pub fn on_screen(&mut self) -> Result<String> {
        let p = self.request(
            "com.webos.applicationManager/getForegroundAppInfo",
            json!({}),
        )?;
        Ok(p["appId"].as_str().unwrap_or_default().to_owned())
    }

    /// Shows an HDMI input, unless it is on screen already or the TV is off.
    pub fn show(&mut self, hdmi: u8) -> Result<Switched> {
        let app = self.on_screen()?;
        if app.is_empty() {
            return Ok(Switched::TvOff);
        }
        if app == format!("com.webos.app.hdmi{hdmi}") {
            return Ok(Switched::AlreadyThere);
        }
        self.request("tv/switchInput", json!({"inputId": format!("HDMI_{hdmi}")}))?;
        Ok(Switched::Done)
    }

    /// How long to wait for each answer from now on.
    pub fn set_timeout(&self, t: Duration) -> Result<()> {
        Ok(self.ws.get_ref().sock.set_read_timeout(Some(t))?)
    }
}
