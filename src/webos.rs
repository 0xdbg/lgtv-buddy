use crate::config::{Device, parse_mac};
use anyhow::{Context, Result, bail, ensure};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{ErrorKind, Write},
    net::{Ipv4Addr, SocketAddrV4},
    path::Path,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::{TcpStream, UdpSocket},
    time::{Instant, sleep, timeout},
};
use tokio_tungstenite::{WebSocketStream, client_async, tungstenite::Message};

pub const POWER_STATE: &str = "com.webos.service.tvpower/power/getPowerState";
pub const SCREEN_ON: &str = "com.webos.service.tvpower/power/turnOnScreen";
pub const SCREEN_OFF: &str = "com.webos.service.tvpower/power/turnOffScreen";
pub const FOREGROUND: &str = "com.webos.applicationManager/getForegroundAppInfo";
pub const LAUNCH: &str = "system.launcher/launch";
pub const TURN_OFF: &str = "system/turnOff";

const REQUEST_TIME: Duration = Duration::from_secs(5);
const PAIR_TIME: Duration = Duration::from_secs(45);
const WAKE_TIME: Duration = Duration::from_secs(30);

trait Transport: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Transport for T {}
type Socket = WebSocketStream<Box<dyn Transport>>;

#[derive(Deserialize, Serialize)]
struct Pairing {
    endpoint: String,
    client_key: String,
    manifest_index: usize,
    fingerprint: Option<String>,
}

pub struct Client<'a> {
    device: &'a Device,
    socket: Socket,
    fingerprint: Option<String>,
    sequence: u32,
}

impl<'a> Client<'a> {
    #[cfg(feature = "gui")]
    pub fn is_paired(device: &Device, state: &Path) -> Result<bool> {
        Ok(Self::load_pairing(device, state)?.is_some())
    }

    pub async fn pair(device: &'a Device, state: &Path) -> Result<Value> {
        let existing = Self::load_pairing(device, state)?;
        let pinned = existing
            .as_ref()
            .and_then(|saved| saved.fingerprint.as_deref());
        let manifests = manifests()?;
        for (index, manifest) in manifests.iter().enumerate() {
            let mut client = Self::connect(device, pinned, true, "/").await?;
            let registration = client.register(manifest, None).await;
            client.close().await;
            match registration? {
                Registration::Accepted(Some(key)) => {
                    let pairing = Pairing {
                        endpoint: endpoint(device),
                        client_key: key,
                        manifest_index: index,
                        fingerprint: client.fingerprint,
                    };
                    Self::save_pairing(device, state, &pairing)?;
                    return Ok(json!({"paired": true, "tls_sha256": pairing.fingerprint}));
                }
                Registration::Rejected(reason)
                    if reason.to_ascii_lowercase().contains("manifest")
                        && index + 1 < manifests.len() => {}
                Registration::Rejected(reason) => bail!("pairing refused: {reason}"),
                Registration::Accepted(None) => bail!("TV did not provide a pairing key"),
            }
        }
        bail!("TV did not accept a pairing manifest")
    }

    pub async fn open(device: &'a Device, state: &Path) -> Result<Self> {
        let pairing = Self::load_pairing(device, state)?
            .context("device is unpaired; turn it on and run pair")?;
        Self::open_with(device, &pairing).await
    }

    async fn open_with(device: &'a Device, pairing: &Pairing) -> Result<Self> {
        let mut client = Self::connect(device, pairing.fingerprint.as_deref(), false, "/").await?;
        let manifests = manifests()?;
        let manifest = manifests
            .get(pairing.manifest_index)
            .context("invalid saved manifest index")?;
        match client.register(manifest, Some(&pairing.client_key)).await? {
            Registration::Accepted(_) => Ok(client),
            Registration::Rejected(reason) => {
                Err(IdentityError(format!("registration refused: {reason}; run pair again")).into())
            }
        }
    }

    pub async fn wake(device: &'a Device, state: &Path, switch_input: bool) -> Result<Value> {
        let pairing = Self::load_pairing(device, state)?
            .context("device is unpaired; turn it on and run pair")?;
        let wol = if device.macs.is_empty() {
            None
        } else {
            Some(WakeOnLan::new(device).await?)
        };
        let deadline = Instant::now() + WAKE_TIME;
        let mut toggled_standby = false;
        let mut client = loop {
            if let Some(wol) = &wol {
                wol.send().await?;
            }
            let attempt = timeout(Duration::from_secs(3), async {
                let mut client = Self::open_with(device, &pairing).await?;
                let power = client.request(POWER_STATE, json!({})).await?;
                match power["state"].as_str() {
                    Some("Active") => {}
                    Some("Active Standby") => {
                        if !toggled_standby && power["processing"].as_str().unwrap_or("").is_empty()
                        {
                            // On models with Always Ready, this endpoint is a power toggle.
                            toggled_standby = true;
                            client.request(TURN_OFF, json!({})).await?;
                        }
                        bail!("TV is in Active Standby");
                    }
                    _ => {
                        client.screen_on().await?;
                    }
                }
                Ok(client)
            })
            .await;
            let error = match attempt {
                Ok(Ok(client)) => break client,
                Ok(Err(error)) if error.is::<IdentityError>() => return Err(error),
                Ok(Err(error)) => error,
                Err(error) => anyhow::Error::from(error).context("wake attempt timed out"),
            };
            if Instant::now() >= deadline {
                return Err(error).context("TV did not wake before the deadline");
            }
            sleep(Duration::from_secs(1)).await;
        };
        let input = match device.hdmi.filter(|_| switch_input) {
            Some(hdmi) => client.set_hdmi(hdmi).await,
            None => Ok(json!({})),
        };
        client.close().await;
        input?;
        Ok(json!({"awake": true}))
    }

    pub async fn power_off(&mut self) -> Result<Value> {
        let power = self.request(POWER_STATE, json!({})).await?;
        match power["state"].as_str().context("missing TV power state")? {
            "Active" | "Screen Off" => self.request(TURN_OFF, json!({})).await,
            state => Ok(json!({"skipped": "TV is already inactive", "state": state})),
        }
    }

    pub async fn screen_on(&mut self) -> Result<Value> {
        let result = self.request(SCREEN_ON, json!({})).await;
        if result.is_err()
            && self
                .request(POWER_STATE, json!({}))
                .await
                .is_ok_and(|state| {
                    state["state"]
                        .as_str()
                        .is_some_and(|s| s.eq_ignore_ascii_case("active"))
                })
        {
            return Ok(json!({"state": "Active"}));
        }
        result
    }

    pub async fn set_hdmi(&mut self, input: u8) -> Result<Value> {
        self.request(LAUNCH, json!({"id": format!("com.webos.app.hdmi{input}")}))
            .await
    }

    pub async fn button(&mut self, key: &str) -> Result<Value> {
        ensure!(
            !key.is_empty()
                && key
                    .bytes()
                    .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_'),
            "button must contain uppercase letters, digits or underscores"
        );
        let info = self
            .request(
                "com.webos.service.networkinput/getPointerInputSocket",
                json!({}),
            )
            .await?;
        let uri = info["socketPath"]
            .as_str()
            .context("missing input socket address")?;
        let (_, endpoint_and_path) = uri.split_once("://").context("invalid input socket URL")?;
        let (_, path) = endpoint_and_path
            .split_once('/')
            .context("missing input socket path")?;
        // Keep the configured address, port and TLS pin for the secondary socket.
        let mut input = Self::connect(
            self.device,
            self.fingerprint.as_deref(),
            false,
            &format!("/{path}"),
        )
        .await?;
        timeout(
            REQUEST_TIME,
            input
                .socket
                .send(Message::Text(format!("type:button\nname:{key}\n\n").into())),
        )
        .await
        .context("input socket timed out")??;
        input.close().await;
        Ok(json!({"sent": key}))
    }

    pub async fn close(&mut self) {
        let _ = timeout(Duration::from_millis(250), self.socket.close(None)).await;
    }

    pub async fn request(&mut self, uri: &str, payload: Value) -> Result<Value> {
        let uri = uri.strip_prefix("ssap://").unwrap_or(uri);
        ensure!(
            uri.split_once('/')
                .is_some_and(|(service, method)| !service.is_empty() && !method.is_empty())
                && !uri.contains("://")
                && !uri.chars().any(char::is_whitespace),
            "expected an SSAP service/method"
        );
        ensure!(payload.is_object(), "SSAP payload must be a JSON object");
        self.sequence += 1;
        let id = format!("request-{}", self.sequence);
        timeout(REQUEST_TIME, async {
            self.send(json!({"id": id, "type": "request", "uri": format!("ssap://{uri}"), "payload": payload})).await?;
            let reply = self.reply(&id, |_| true).await?;
            let payload = &reply["payload"];
            ensure!(reply["type"] == "response" && payload.is_object() && payload["returnValue"] != false,
                "SSAP {uri} failed: {}", error_text(&reply));
            Ok(payload.clone())
        }).await.context("SSAP request timed out")?
    }

    async fn connect(
        device: &'a Device,
        pin: Option<&str>,
        allow_first_use: bool,
        path: &str,
    ) -> Result<Self> {
        timeout(REQUEST_TIME, async {
            let address = device.address;
            let port = device.port();
            let tcp = TcpStream::connect((address, port))
                .await
                .with_context(|| format!("connecting to {address}:{port}"))?;
            let (stream, fingerprint): (Box<dyn Transport>, Option<String>) = if device.plaintext {
                (Box::new(tcp), None)
            } else {
                ensure!(
                    pin.is_some() || allow_first_use,
                    "missing TLS pin; run pair"
                );
                // webOS serves a self-signed certificate. Verify its saved fingerprint
                // before performing the WebSocket handshake or sending a pairing key.
                let tls = native_tls::TlsConnector::builder()
                    .danger_accept_invalid_certs(true)
                    .danger_accept_invalid_hostnames(true)
                    .build()?;
                let tls = tokio_native_tls::TlsConnector::from(tls)
                    .connect(&address.to_string(), tcp)
                    .await?;
                let certificate = tls
                    .get_ref()
                    .peer_certificate()?
                    .context("TV did not send a TLS certificate")?;
                let fingerprint = format!("{:x}", Sha256::digest(certificate.to_der()?));
                if pin.is_some_and(|pin| pin != fingerprint) {
                    return Err(IdentityError(format!(
                        "TV TLS certificate changed (received {fingerprint})"
                    ))
                    .into());
                }
                (Box::new(tls), Some(fingerprint))
            };
            let scheme = if device.plaintext { "ws" } else { "wss" };
            let (socket, _) =
                client_async(format!("{scheme}://{address}:{port}{path}"), stream).await?;
            Ok(Self {
                device,
                socket,
                fingerprint,
                sequence: 0,
            })
        })
        .await
        .context("TV connection timed out")?
    }

    async fn register(&mut self, manifest: &Value, key: Option<&str>) -> Result<Registration> {
        let id = "register_0";
        let mut payload =
            json!({"forcePairing": false, "pairingType": "PROMPT", "manifest": manifest});
        if let Some(key) = key {
            payload["client-key"] = json!(key);
        }
        timeout(
            if key.is_some() {
                REQUEST_TIME
            } else {
                PAIR_TIME
            },
            async {
                self.send(json!({"id": id, "type": "register", "payload": payload}))
                    .await?;
                let reply = self
                    .reply(id, |message| {
                        message["type"] == "registered"
                            || message["type"] == "error"
                            || message["payload"]["returnValue"] == false
                    })
                    .await?;
                if reply["type"] == "registered" {
                    Ok(Registration::Accepted(
                        reply["payload"]["client-key"].as_str().map(str::to_owned),
                    ))
                } else {
                    Ok(Registration::Rejected(error_text(&reply)))
                }
            },
        )
        .await
        .context("registration timed out; check the pairing prompt on the TV")?
    }

    async fn send(&mut self, value: Value) -> Result<()> {
        self.socket
            .send(Message::Text(value.to_string().into()))
            .await?;
        Ok(())
    }

    async fn reply(&mut self, id: &str, accept: impl Fn(&Value) -> bool) -> Result<Value> {
        while let Some(message) = self.socket.next().await {
            match message? {
                Message::Text(text) => {
                    let value: Value =
                        serde_json::from_str(&text).context("invalid JSON from TV")?;
                    if value["id"] == id && accept(&value) {
                        return Ok(value);
                    }
                }
                Message::Ping(_) => self.socket.flush().await?,
                Message::Close(_) => break,
                _ => {}
            }
        }
        bail!("TV closed the connection before replying")
    }

    fn load_pairing(device: &Device, state: &Path) -> Result<Option<Pairing>> {
        let path = state.join(format!("{}.json", device.name));
        let data = match fs::read(&path) {
            Ok(data) => data,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
        };
        let pairing: Pairing =
            serde_json::from_slice(&data).with_context(|| format!("reading {}", path.display()))?;
        Ok((pairing.endpoint == endpoint(device)).then_some(pairing))
    }

    fn save_pairing(device: &Device, state: &Path, pairing: &Pairing) -> Result<()> {
        fs::create_dir_all(state).with_context(|| format!("creating {}", state.display()))?;
        let mut file = tempfile::NamedTempFile::new_in(state)?;
        serde_json::to_writer(&mut file, pairing)?;
        file.flush()?;
        file.as_file().sync_all()?;
        file.persist(state.join(format!("{}.json", device.name)))?;
        Ok(())
    }
}

#[derive(Debug)]
struct IdentityError(String);

impl std::fmt::Display for IdentityError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for IdentityError {}

enum Registration {
    Accepted(Option<String>),
    Rejected(String),
}

fn endpoint(device: &Device) -> String {
    format!(
        "{}://{}:{}",
        if device.plaintext { "ws" } else { "wss" },
        device.address,
        device.port()
    )
}

fn manifests() -> Result<Vec<Value>> {
    Ok(serde_json::from_str(include_str!("manifests.json"))?)
}

fn error_text(message: &Value) -> String {
    message["error"]
        .as_str()
        .or(message["payload"]["errorText"].as_str())
        .filter(|text| !text.is_empty())
        .unwrap_or("TV rejected the request")
        .to_owned()
}

struct WakeOnLan {
    socket: UdpSocket,
    destination: SocketAddrV4,
    macs: Vec<[u8; 6]>,
}

impl WakeOnLan {
    async fn new(device: &Device) -> Result<Self> {
        let macs = device
            .macs
            .iter()
            .map(|mac| parse_mac(mac))
            .collect::<Result<_>>()?;
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
        socket.set_broadcast(true)?;
        let destination = device
            .wake_to
            .unwrap_or(SocketAddrV4::new(Ipv4Addr::BROADCAST, 9));
        Ok(Self {
            socket,
            destination,
            macs,
        })
    }

    async fn send(&self) -> Result<()> {
        for mac in &self.macs {
            self.socket
                .send_to(&magic_packet(*mac), self.destination)
                .await
                .with_context(|| format!("sending Wake-on-LAN to {}", self.destination))?;
        }
        Ok(())
    }
}

fn magic_packet(mac: [u8; 6]) -> [u8; 102] {
    let mut packet = [0xff; 102];
    for block in packet[6..].as_chunks_mut::<6>().0 {
        *block = mac;
    }
    packet
}

pub async fn send_wol(device: &Device) -> Result<Value> {
    ensure!(
        !device.macs.is_empty(),
        "configure at least one MAC address for Wake-on-LAN"
    );
    WakeOnLan::new(device).await?.send().await?;
    Ok(json!({"sent": true}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use openssl::{
        asn1::{Asn1Integer, Asn1Time},
        bn::BigNum,
        hash::MessageDigest,
        pkey::PKey,
        rsa::Rsa,
        x509::{X509, X509Name},
    };
    use std::{net::SocketAddr, os::unix::fs::PermissionsExt};
    use tokio::net::TcpListener;
    use tokio_tungstenite::accept_async;

    fn device(address: SocketAddr, plaintext: bool) -> Device {
        serde_json::from_value(json!({
            "name": "desk", "address": address.ip(), "port": address.port(),
            "plaintext": plaintext, "macs": ["00:11:22:33:44:55"]
        }))
        .unwrap()
    }

    async fn receive<T: Transport>(server: &mut WebSocketStream<T>) -> Result<Value> {
        let message = server.next().await.context("missing client message")??;
        Ok(serde_json::from_str(message.to_text()?)?)
    }

    async fn reply<T: Transport>(server: &mut WebSocketStream<T>, reply: Value) -> Result<()> {
        server.send(Message::Text(reply.to_string().into())).await?;
        Ok(())
    }

    #[tokio::test]
    async fn pairing_reuses_key_and_matches_request_ids() -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let device = device(listener.local_addr()?, true);
        let state = tempfile::tempdir()?;
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await?;
            let mut socket = accept_async(stream).await?;
            let request = receive(&mut socket).await?;
            assert_eq!(request["type"], "register");
            assert!(request["payload"].get("client-key").is_none());
            assert!(request["payload"]["manifest"]["permissions"].is_array());
            reply(&mut socket, json!({"id":"register_0","type":"response","payload":{"pairingType":"PROMPT","returnValue":true}})).await?;
            reply(
                &mut socket,
                json!({"id":"register_0","type":"registered","payload":{"client-key":"test-key"}}),
            )
            .await?;

            let (stream, _) = listener.accept().await?;
            let mut socket = accept_async(stream).await?;
            let request = receive(&mut socket).await?;
            assert_eq!(request["payload"]["client-key"], "test-key");
            reply(
                &mut socket,
                json!({"id":"register_0","type":"registered","payload":{}}),
            )
            .await?;
            let request = receive(&mut socket).await?;
            assert_eq!(request["uri"], format!("ssap://{POWER_STATE}"));
            reply(
                &mut socket,
                json!({"id":"unrelated","type":"response","payload":{"state":"Active"}}),
            )
            .await?;
            reply(&mut socket, json!({"id":request["id"],"type":"response","payload":{"state":"Active Standby","returnValue":true}})).await?;
            Ok::<_, anyhow::Error>(())
        });

        assert_eq!(Client::pair(&device, state.path()).await?["paired"], true);
        let file = state.path().join("desk.json");
        assert_eq!(fs::metadata(&file)?.permissions().mode() & 0o777, 0o600);
        let mut client = Client::open(&device, state.path()).await?;
        // Off must never toggle an Always Ready TV back on.
        assert_eq!(client.power_off().await?["state"], "Active Standby");
        timeout(REQUEST_TIME, server).await???;
        Ok(())
    }

    #[tokio::test]
    async fn wake_sends_a_magic_packet_to_the_configured_destination() -> Result<()> {
        let listener = UdpSocket::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let mut device = device(address, true);
        let SocketAddr::V4(address) = address else {
            unreachable!()
        };
        device.wake_to = Some(address);
        send_wol(&device).await?;
        let mut packet = [0; 128];
        let (size, _) = timeout(REQUEST_TIME, listener.recv_from(&mut packet)).await??;
        assert_eq!(size, 102);
        assert_eq!(packet[..6], [0xff; 6]);
        for block in packet[6..size].as_chunks::<6>().0 {
            assert_eq!(*block, [0x00, 0x11, 0x22, 0x33, 0x44, 0x55]);
        }
        Ok(())
    }

    fn tls_identity(serial: u32) -> Result<native_tls::Identity> {
        let key = PKey::from_rsa(Rsa::generate(2048)?)?;
        let mut name = X509Name::builder()?;
        name.append_entry_by_text("CN", "test-webos")?;
        let name = name.build();
        let mut cert = X509::builder()?;
        cert.set_version(2)?;
        let serial = BigNum::from_u32(serial)?;
        let serial = Asn1Integer::from_bn(&serial)?;
        cert.set_serial_number(&serial)?;
        cert.set_subject_name(&name)?;
        cert.set_issuer_name(&name)?;
        let not_before = Asn1Time::days_from_now(0)?;
        let not_after = Asn1Time::days_from_now(1)?;
        cert.set_not_before(&not_before)?;
        cert.set_not_after(&not_after)?;
        cert.set_pubkey(&key)?;
        cert.sign(&key, MessageDigest::sha256())?;
        Ok(native_tls::Identity::from_pkcs8(
            &cert.build().to_pem()?,
            &key.private_key_to_pem_pkcs8()?,
        )?)
    }

    #[tokio::test]
    async fn tls_key_is_never_sent_if_the_certificate_changes() -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let device = device(listener.local_addr()?, false);
        let state = tempfile::tempdir()?;
        let initial_tls =
            tokio_native_tls::TlsAcceptor::from(native_tls::TlsAcceptor::new(tls_identity(1)?)?);
        let changed_tls =
            tokio_native_tls::TlsAcceptor::from(native_tls::TlsAcceptor::new(tls_identity(2)?)?);
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await?;
            let mut socket = accept_async(initial_tls.accept(stream).await?).await?;
            receive(&mut socket).await?;
            reply(
                &mut socket,
                json!({"id":"register_0","type":"registered","payload":{"client-key":"test-key"}}),
            )
            .await?;

            let (stream, _) = listener.accept().await?;
            let mut stream = changed_tls.accept(stream).await?;
            let mut byte = [0];
            // The client must close before it writes a WebSocket handshake.
            match tokio::io::AsyncReadExt::read(&mut stream, &mut byte).await {
                Ok(0) => {}
                Err(error)
                    if matches!(
                        error.kind(),
                        ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset
                    ) => {}
                other => panic!("unexpected TLS application data: {other:?}"),
            }
            Ok::<_, anyhow::Error>(())
        });

        let pairing = Client::pair(&device, state.path()).await?;
        assert_eq!(pairing["tls_sha256"].as_str().map(str::len), Some(64));
        let Err(error) = Client::open(&device, state.path()).await else {
            panic!("accepted a changed certificate");
        };
        assert!(error.to_string().contains("TLS certificate changed"));
        timeout(REQUEST_TIME, server).await???;
        Ok(())
    }
}
