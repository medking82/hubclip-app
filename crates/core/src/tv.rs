//! Controls an LG webOS TV over the local network.
use crate::screen::Switched;
use crate::{address, config, resolver::Resolver, stop::Stop};
use anyhow::{Context, Result, anyhow, bail};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::net::{IpAddr, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tungstenite::{Message, WebSocket};

const SWITCH_INPUT: &str = "tv/switchInput";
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
    _cancel: Option<Arc<TcpStream>>,
}

/// Registration reached the TV, but permission was refused or never arrived.
#[derive(Debug)]
pub(crate) struct NotAllowed;

impl std::fmt::Display for NotAllowed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the TV did not allow this computer")
    }
}

impl std::error::Error for NotAllowed {}

impl Tv {
    /// Where this TV answered.
    pub(crate) fn address(&self) -> Option<IpAddr> {
        self.ws.get_ref().sock.peer_addr().ok().map(|a| a.ip())
    }

    /// Connects and registers. Without a pairing the TV asks its viewer to
    /// allow it, and this waits up to `prompt_wait` for the answer.
    pub fn connect(
        host: &str,
        pairing: Option<&Pairing>,
        prompt_wait: Duration,
    ) -> Result<(Self, Pairing)> {
        Self::connect_in(&config::dir()?, host, pairing, prompt_wait, None)
    }

    pub(crate) fn connect_in(
        dir: &Path,
        host: &str,
        pairing: Option<&Pairing>,
        prompt_wait: Duration,
        cancel: Option<(&Resolver, &Stop)>,
    ) -> Result<(Self, Pairing)> {
        let tcp = address::connect_in(dir, host, PORT, TIMEOUT, cancel)?;
        Self::register(
            tcp,
            host,
            pairing,
            prompt_wait,
            cancel.map(|(_, stop)| stop),
            None,
        )
    }

    pub(crate) fn connect_for_setup(
        host: &str,
        pairing: Option<&Pairing>,
        prompt_wait: Duration,
        resolver: &Resolver,
        stop: &Stop,
        prompt: &dyn Fn(),
    ) -> Result<(Self, Pairing)> {
        let tcp = address::connect_uncached(host, PORT, TIMEOUT, resolver, stop)?;
        Self::register(tcp, host, pairing, prompt_wait, Some(stop), Some(prompt))
    }

    fn register(
        tcp: TcpStream,
        host: &str,
        pairing: Option<&Pairing>,
        prompt_wait: Duration,
        stop: Option<&Stop>,
        prompt: Option<&dyn Fn()>,
    ) -> Result<(Self, Pairing)> {
        let cancel = stop.map(|stop| stop.socket(&tcp)).transpose()?;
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
        let mut tv = Self {
            ws,
            next_id: 0,
            _cancel: cancel,
        };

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
        } else if let Some(prompt) = prompt {
            prompt();
        }
        tv.send(&json!({"type": "register", "id": "register", "payload": payload}))?;
        let permission = |error: anyhow::Error| {
            if prompt.is_some() {
                error.context(NotAllowed)
            } else {
                error
            }
        };
        let key = loop {
            let m = tv.receive("register").map_err(|error| {
                if prompt.is_some()
                    && pairing.is_none()
                    && error
                        .chain()
                        .any(|cause| match cause.downcast_ref::<tungstenite::Error>() {
                            Some(tungstenite::Error::Io(io)) => {
                                matches!(
                                    io.kind(),
                                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                                )
                            }
                            _ => false,
                        })
                {
                    permission(error)
                } else {
                    error
                }
            })?;
            match m["type"].as_str() {
                Some("registered") => break m["payload"]["client-key"].as_str().map(str::to_owned),
                Some("error") => {
                    return Err(permission(anyhow!("the TV refused: {}", m["error"])));
                }
                // A pairing the TV no longer knows must not raise a prompt.
                _ if pairing.is_some() => {
                    return Err(permission(anyhow!(
                        "the TV forgot this computer; pair again"
                    )));
                }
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
        let id = self.send_request(uri, payload)?;
        self.answer(uri, &id)
    }

    fn send_request(&mut self, uri: &str, payload: Value) -> Result<String> {
        self.next_id += 1;
        let id = format!("request-{}", self.next_id);
        self.send(&json!({"type": "request", "id": id, "uri": format!("ssap://{uri}"), "payload": payload}))?;
        Ok(id)
    }

    fn answer(&mut self, uri: &str, id: &str) -> Result<Value> {
        let mut m = self.receive(id)?;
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
        Ok(self.show_if(hdmi, |send| send().map(Some))?.unwrap())
    }

    /// Check permission at the point the switch is sent, after asking what's
    /// on screen. The caller can release its guard before the TV answers.
    pub(crate) fn show_if(
        &mut self,
        hdmi: u8,
        send: impl FnOnce(&mut dyn FnMut() -> Result<String>) -> Result<Option<String>>,
    ) -> Result<Option<Switched>> {
        let app = self.on_screen()?;
        if app.is_empty() {
            return Ok(Some(Switched::TvOff));
        }
        if app == format!("com.webos.app.hdmi{hdmi}") {
            return Ok(Some(Switched::AlreadyThere));
        }
        let Some(id) = send(&mut || self.send_switch(hdmi))? else {
            return Ok(None);
        };
        self.answer(SWITCH_INPUT, &id)?;
        Ok(Some(Switched::Done))
    }

    fn send_switch(&mut self, hdmi: u8) -> Result<String> {
        self.send_request(SWITCH_INPUT, json!({"inputId": format!("HDMI_{hdmi}")}))
    }

    // The trial has already read the foreground, so it can switch directly.
    pub(crate) fn switch_input(&mut self, hdmi: u8) -> Result<()> {
        let id = self.send_switch(hdmi)?;
        self.answer(SWITCH_INPUT, &id)?;
        Ok(())
    }

    // Restoring the picture may mean going back to an app rather than an input.
    pub(crate) fn launch(&mut self, app: &str) -> Result<()> {
        self.request("system.launcher/launch", json!({"id": app}))?;
        Ok(())
    }

    /// How long to wait for each answer from now on.
    pub fn set_timeout(&self, t: Duration) -> Result<()> {
        Ok(self.ws.get_ref().sock.set_read_timeout(Some(t))?)
    }
}
