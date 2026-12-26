use std::net::{SocketAddr, SocketAddrV4};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use rand::rngs::OsRng;
use rsa::pkcs8::{DecodePrivateKey, EncodePrivateKey, LineEnding};
use rsa::traits::PublicKeyParts;
use rsa::{BigUint, Pkcs1v15Sign, RsaPrivateKey, RsaPublicKey};
use sha1::Sha1;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::tv_identity::PrivateIpv4;
use crate::shared::ports::{AdbKeyPair, FireTvAdbState};

const ADB_PORT: u16 = 5555;
const ADB_VERSION: u32 = 0x0100_0000;
const ADB_MAX_DATA: u32 = 256 * 1024;

const CMD_CNXN: u32 = 0x4e58_4e43; // "CNXN"
const CMD_AUTH: u32 = 0x4854_5541; // "AUTH"
const CMD_OPEN: u32 = 0x4e45_504f; // "OPEN"
const CMD_OKAY: u32 = 0x5941_4b4f; // "OKAY"
const CMD_WRTE: u32 = 0x4554_5257; // "WRTE"
const CMD_CLSE: u32 = 0x4553_4c43; // "CLSE"

const AUTH_TOKEN: u32 = 1;
const AUTH_SIGNATURE: u32 = 2;
const AUTH_RSAPUBLICKEY: u32 = 3;

const ANDROID_PUBKEY_MODULUS_WORDS: usize = 64; // 2048 bits / 32 bits
const ANDROID_PUBKEY_BYTES: usize = 4 + 4 + (ANDROID_PUBKEY_MODULUS_WORDS * 4) * 2 + 4; // 524 bytes

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdbPacket {
    pub command: u32,
    pub arg0: u32,
    pub arg1: u32,
    pub data: Vec<u8>,
}

impl AdbPacket {
    pub fn new(command: u32, arg0: u32, arg1: u32, data: Vec<u8>) -> Self {
        Self {
            command,
            arg0,
            arg1,
            data,
        }
    }

    pub fn checksum(data: &[u8]) -> u32 {
        data.iter().fold(0u32, |acc, &b| acc.wrapping_add(b as u32))
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(24 + self.data.len());
        buf.extend_from_slice(&self.command.to_le_bytes());
        buf.extend_from_slice(&self.arg0.to_le_bytes());
        buf.extend_from_slice(&self.arg1.to_le_bytes());
        buf.extend_from_slice(&(self.data.len() as u32).to_le_bytes());
        buf.extend_from_slice(&Self::checksum(&self.data).to_le_bytes());
        buf.extend_from_slice(&(self.command ^ 0xffff_ffff).to_le_bytes());
        buf.extend_from_slice(&self.data);
        buf
    }

    pub async fn read_from<R: AsyncReadExt + Unpin>(
        reader: &mut R,
        timeout: Duration,
    ) -> Result<Self, AppError> {
        let mut hdr = [0u8; 24];
        tokio::time::timeout(timeout, reader.read_exact(&mut hdr))
            .await
            .map_err(|_| {
                AppError::from(DiagnosticIncident::firetv_request_failed(
                    "adb:5555",
                    "Timeout leyendo encabezado ADB.",
                ))
            })?
            .map_err(|e| {
                AppError::from(DiagnosticIncident::firetv_request_failed(
                    "adb:5555",
                    format!("Error I/O leyendo encabezado ADB: {e}"),
                ))
            })?;

        let command = u32::from_le_bytes(hdr[0..4].try_into().unwrap());
        let arg0 = u32::from_le_bytes(hdr[4..8].try_into().unwrap());
        let arg1 = u32::from_le_bytes(hdr[8..12].try_into().unwrap());
        let data_len = u32::from_le_bytes(hdr[12..16].try_into().unwrap()) as usize;
        let _checksum = u32::from_le_bytes(hdr[16..20].try_into().unwrap());
        let magic = u32::from_le_bytes(hdr[20..24].try_into().unwrap());

        if magic != (command ^ 0xffff_ffff) {
            return Err(DiagnosticIncident::firetv_request_failed(
                "adb:5555",
                "Encabezado ADB inválido (magic mismatch).",
            )
            .into());
        }
        if data_len > (ADB_MAX_DATA as usize) * 4 {
            return Err(DiagnosticIncident::firetv_request_failed(
                "adb:5555",
                format!("Payload ADB demasiado grande: {data_len} bytes."),
            )
            .into());
        }

        let mut data = vec![0u8; data_len];
        if data_len > 0 {
            tokio::time::timeout(timeout, reader.read_exact(&mut data))
                .await
                .map_err(|_| {
                    AppError::from(DiagnosticIncident::firetv_request_failed(
                        "adb:5555",
                        "Timeout leyendo payload ADB.",
                    ))
                })?
                .map_err(|e| {
                    AppError::from(DiagnosticIncident::firetv_request_failed(
                        "adb:5555",
                        format!("Error I/O leyendo payload ADB: {e}"),
                    ))
                })?;
        }

        Ok(Self {
            command,
            arg0,
            arg1,
            data,
        })
    }

    pub async fn write_to<W: AsyncWriteExt + Unpin>(&self, writer: &mut W) -> Result<(), AppError> {
        let encoded = self.encode();
        writer.write_all(&encoded).await.map_err(|e| {
            AppError::from(DiagnosticIncident::firetv_request_failed(
                "adb:5555",
                format!("Error escribiendo paquete ADB: {e}"),
            ))
        })?;
        writer.flush().await.map_err(|e| {
            AppError::from(DiagnosticIncident::firetv_request_failed(
                "adb:5555",
                format!("Error haciendo flush ADB: {e}"),
            ))
        })?;
        Ok(())
    }
}

/// Generates a fresh RSA-2048 keypair in PKCS#8 PEM + Android `mincrypt` 524-byte Base64 format.
pub fn generate_adb_keypair() -> Result<AdbKeyPair, AppError> {
    let mut rng = OsRng;
    let private_key = RsaPrivateKey::new(&mut rng, 2048).map_err(|e| {
        AppError::from(DiagnosticIncident::storage_io_error(
            "adbkey",
            format!("No se pudo generar llave RSA-2048 ADB: {e}"),
        ))
    })?;
    let private_pem = private_key
        .to_pkcs8_pem(LineEnding::LF)
        .map_err(|e| {
            AppError::from(DiagnosticIncident::storage_io_error(
                "adbkey",
                format!("No se pudo codificar PEM RSA-2048: {e}"),
            ))
        })?
        .to_string();
    let public_key = RsaPublicKey::from(&private_key);
    let mincrypt_bytes = encode_android_mincrypt_pubkey(&public_key)?;
    let public_android_b64 = format!("{} roku-web-hub@lan", BASE64_STANDARD.encode(mincrypt_bytes));

    Ok(AdbKeyPair {
        private_pem,
        public_android_b64,
    })
}

/// Encodes an RSA-2048 public key into Android's 524-byte `mincrypt` `RSAPublicKey` struct.
pub fn encode_android_mincrypt_pubkey(pub_key: &RsaPublicKey) -> Result<[u8; ANDROID_PUBKEY_BYTES], AppError> {
    let n = pub_key.n();
    let n_bytes = n.to_bytes_le();
    if n_bytes.len() > ANDROID_PUBKEY_MODULUS_WORDS * 4 {
        return Err(DiagnosticIncident::storage_io_error(
            "adbkey.pub",
            format!("Módulo RSA inesperado ({} bytes).", n_bytes.len()),
        )
        .into());
    }

    let mut n_le = [0u8; ANDROID_PUBKEY_MODULUS_WORDS * 4];
    n_le[..n_bytes.len()].copy_from_slice(&n_bytes);
    let n0 = u32::from_le_bytes(n_le[0..4].try_into().unwrap());
    let n0inv = 0u32.wrapping_sub(mod_inv_u32(n0));

    let r = BigUint::from(1u32) << 2048usize;
    let rr = (&r * &r) % n;
    let rr_bytes = rr.to_bytes_le();
    let mut rr_le = [0u8; ANDROID_PUBKEY_MODULUS_WORDS * 4];
    let copy_len = rr_bytes.len().min(rr_le.len());
    rr_le[..copy_len].copy_from_slice(&rr_bytes[..copy_len]);

    let e_bytes = pub_key.e().to_bytes_le();
    let mut e_arr = [0u8; 4];
    let e_len = e_bytes.len().min(4);
    e_arr[..e_len].copy_from_slice(&e_bytes[..e_len]);
    let exponent = u32::from_le_bytes(e_arr);

    let mut out = [0u8; ANDROID_PUBKEY_BYTES];
    out[0..4].copy_from_slice(&(ANDROID_PUBKEY_MODULUS_WORDS as u32).to_le_bytes());
    out[4..8].copy_from_slice(&n0inv.to_le_bytes());
    out[8..264].copy_from_slice(&n_le);
    out[264..520].copy_from_slice(&rr_le);
    out[520..524].copy_from_slice(&exponent.to_le_bytes());
    Ok(out)
}

fn mod_inv_u32(a: u32) -> u32 {
    // Newton-Raphson modular inverse mod 2^32 (valid for odd `a`).
    let mut x: u32 = 1;
    for _ in 0..5 {
        x = x.wrapping_mul(2u32.wrapping_sub(a.wrapping_mul(x)));
    }
    x
}

fn sign_adb_token(private_pem: &str, token: &[u8]) -> Result<Vec<u8>, AppError> {
    let private_key = RsaPrivateKey::from_pkcs8_pem(private_pem).map_err(|e| {
        AppError::from(DiagnosticIncident::storage_io_error(
            "adbkey",
            format!("No se pudo leer llave privada PEM ADB: {e}"),
        ))
    })?;
    private_key
        .sign(Pkcs1v15Sign::new::<Sha1>(), token)
        .map_err(|e| {
            AppError::from(DiagnosticIncident::firetv_request_failed(
                "adb:auth",
                format!("No se pudo firmar token ADB: {e}"),
            ))
        })
}

/// Pure-Rust async ADB `:5555` adapter over `tokio::net::TcpStream` + RustCrypto RSA-2048.
#[derive(Debug, Clone, Default)]
pub struct PureRustAdbAdapter;

impl PureRustAdbAdapter {
    pub fn new() -> Self {
        Self
    }

    async fn connect_authenticated(
        &self,
        ip: PrivateIpv4,
        keys: &AdbKeyPair,
        auth_wait_timeout: Duration,
    ) -> Result<TcpStream, AppError> {
        let addr = SocketAddr::V4(SocketAddrV4::new(ip.inner(), ADB_PORT));
        let mut stream = tokio::time::timeout(Duration::from_secs(3), TcpStream::connect(addr))
            .await
            .map_err(|_| {
                AppError::from(DiagnosticIncident::firetv_request_failed(
                    &format!("tcp://{ip}:{ADB_PORT}"),
                    "Timeout conectando a ADB :5555 (verifica Depuración ADB activada).",
                ))
            })?
            .map_err(|e| {
                AppError::from(DiagnosticIncident::firetv_request_failed(
                    &format!("tcp://{ip}:{ADB_PORT}"),
                    format!("No se pudo conectar a ADB :5555: {e}"),
                ))
            })?;

        let cnxn = AdbPacket::new(CMD_CNXN, ADB_VERSION, ADB_MAX_DATA, b"host::\0".to_vec());
        cnxn.write_to(&mut stream).await?;

        let mut sent_signature = false;
        let mut sent_pubkey = false;

        for _ in 0..6 {
            let timeout = if sent_pubkey {
                auth_wait_timeout
            } else {
                Duration::from_secs(3)
            };
            let pkt = match AdbPacket::read_from(&mut stream, timeout).await {
                Ok(p) => p,
                Err(_) if sent_pubkey => {
                    return Err(DiagnosticIncident::firetv_adb_unauthorized(format!(
                        "Esperando aceptación RSA en pantalla para {ip}:5555."
                    ))
                    .into());
                }
                Err(e) => return Err(e),
            };

            match pkt.command {
                CMD_CNXN => return Ok(stream),
                CMD_AUTH if pkt.arg0 == AUTH_TOKEN => {
                    if !sent_signature {
                        let sig = sign_adb_token(&keys.private_pem, &pkt.data)?;
                        let resp = AdbPacket::new(CMD_AUTH, AUTH_SIGNATURE, 0, sig);
                        resp.write_to(&mut stream).await?;
                        sent_signature = true;
                    } else if !sent_pubkey {
                        let mut pub_payload = keys.public_android_b64.trim().as_bytes().to_vec();
                        pub_payload.push(0);
                        let resp = AdbPacket::new(CMD_AUTH, AUTH_RSAPUBLICKEY, 0, pub_payload);
                        resp.write_to(&mut stream).await?;
                        sent_pubkey = true;
                    } else {
                        return Err(DiagnosticIncident::firetv_adb_unauthorized(format!(
                            "Fire TV ({ip}:5555) rechazó la llave RSA."
                        ))
                        .into());
                    }
                }
                _ => {}
            }
        }

        Err(DiagnosticIncident::firetv_adb_unauthorized(format!(
            "Handshake ADB incompleto en {ip}:5555."
        ))
        .into())
    }

    pub async fn connect_and_verify(
        &self,
        ip: PrivateIpv4,
        keys: &AdbKeyPair,
    ) -> Result<(), AppError> {
        let _stream = self
            .connect_authenticated(ip, keys, Duration::from_secs(6))
            .await?;
        Ok(())
    }

    pub async fn run_shell(
        &self,
        ip: PrivateIpv4,
        keys: &AdbKeyPair,
        cmd: &str,
    ) -> Result<String, AppError> {
        let mut stream = self
            .connect_authenticated(ip, keys, Duration::from_secs(2))
            .await?;

        let local_id: u32 = 1;
        let mut open_payload = format!("shell:{cmd}").into_bytes();
        open_payload.push(0);
        AdbPacket::new(CMD_OPEN, local_id, 0, open_payload)
            .write_to(&mut stream)
            .await?;

        let mut remote_id: Option<u32> = None;
        let mut output = Vec::new();
        let io_timeout = Duration::from_secs(4);

        for _ in 0..256 {
            let pkt = AdbPacket::read_from(&mut stream, io_timeout).await?;
            match pkt.command {
                CMD_OKAY => {
                    if remote_id.is_none() {
                        remote_id = Some(pkt.arg0);
                    }
                }
                CMD_WRTE => {
                    let rid = remote_id.unwrap_or(pkt.arg0);
                    remote_id = Some(rid);
                    output.extend_from_slice(&pkt.data);
                    AdbPacket::new(CMD_OKAY, local_id, rid, Vec::new())
                        .write_to(&mut stream)
                        .await?;
                }
                CMD_CLSE => {
                    let rid = remote_id.unwrap_or(pkt.arg0);
                    let _ = AdbPacket::new(CMD_CLSE, local_id, rid, Vec::new())
                        .write_to(&mut stream)
                        .await;
                    break;
                }
                _ => {}
            }
        }

        Ok(String::from_utf8_lossy(&output).to_string())
    }

    pub async fn keyevent(
        &self,
        ip: PrivateIpv4,
        keys: &AdbKeyPair,
        keycode: u32,
    ) -> Result<(), AppError> {
        let _ = self
            .run_shell(ip, keys, &format!("input keyevent {keycode}"))
            .await?;
        Ok(())
    }

    pub async fn input_text(
        &self,
        ip: PrivateIpv4,
        keys: &AdbKeyPair,
        text: &str,
    ) -> Result<(), AppError> {
        let escaped = escape_adb_input_text(text);
        let _ = self
            .run_shell(ip, keys, &format!("input text {escaped}"))
            .await?;
        Ok(())
    }

    pub async fn launch_view_uri(
        &self,
        ip: PrivateIpv4,
        keys: &AdbKeyPair,
        uri: &str,
    ) -> Result<(), AppError> {
        if uri.is_empty() || uri.chars().any(char::is_control) {
            return Err(DiagnosticIncident::invalid_request(
                "URI inválida para Fire TV ADB (caracteres de control no permitidos).",
                "Usa una URL http/https válida sin saltos de línea.",
            )
            .into());
        }
        let safe_uri = uri.replace('\'', "'\\''");
        let _ = self
            .run_shell(
                ip,
                keys,
                &format!("am start -a android.intent.action.VIEW -d '{safe_uri}'"),
            )
            .await?;
        Ok(())
    }

    pub async fn launch_package(
        &self,
        ip: PrivateIpv4,
        keys: &AdbKeyPair,
        package_name: &str,
    ) -> Result<(), AppError> {
        if package_name.is_empty()
            || !package_name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        {
            return Err(DiagnosticIncident::invalid_request(
                format!("Paquete Android inválido: '{package_name}'"),
                "Usa un nombre de paquete válido (ej. com.netflix.ninja).",
            )
            .into());
        }
        let _ = self
            .run_shell(
                ip,
                keys,
                &format!("monkey -p {package_name} -c android.intent.category.LAUNCHER 1"),
            )
            .await?;
        Ok(())
    }

    pub async fn dumpsys_state(
        &self,
        ip: PrivateIpv4,
        keys: &AdbKeyPair,
    ) -> Result<FireTvAdbState, AppError> {
        let cmd = concat!(
            "dumpsys power | grep -E 'mWakefulness|Display Power'; ",
            "echo '---WIN---'; ",
            "dumpsys window windows | grep -E 'mCurrentFocus|mFocusedApp'; ",
            "echo '---MEDIA---'; ",
            "dumpsys media_session | grep -E 'state=PlaybackState' | head -n 5"
        );
        let raw = self.run_shell(ip, keys, cmd).await?;
        Ok(parse_dumpsys_state(&raw))
    }
}

pub fn escape_adb_input_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for ch in text.chars() {
        if ch.is_control() {
            continue;
        }
        match ch {
            ' ' => out.push_str("%s"),
            '\\' | '"' | '\'' | '$' | '`' | '&' | ';' | '|' | '<' | '>' | '(' | ')' | '*' | '?'
            | '~' | '#' | '!' => {
                out.push('\\');
                out.push(ch);
            }
            c => out.push(c),
        }
    }
    out
}

/// Parses the single-pass `dumpsys power + window + media_session` output into `FireTvAdbState`.
pub fn parse_dumpsys_state(raw: &str) -> FireTvAdbState {
    let mut awake = false;
    let mut current_package: Option<String> = None;
    let mut media_playing: Option<bool> = None;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.contains("mWakefulness=Awake") || trimmed.contains("Display Power: state=ON") {
            awake = true;
        }
        if current_package.is_none()
            && (trimmed.contains("mCurrentFocus=") || trimmed.contains("mFocusedApp="))
        {
            // Example: mCurrentFocus=Window{abc u0 com.netflix.ninja/com.netflix.ninja.MainActivity}
            for token in trimmed.split_whitespace() {
                if let Some((pkg, _activity)) = token.split_once('/') {
                    let clean = pkg.trim_start_matches('{').trim();
                    if clean.contains('.') && !clean.starts_with("Window") {
                        current_package = Some(clean.to_string());
                        break;
                    }
                }
            }
        }
        if trimmed.contains("state=PlaybackState") {
            if trimmed.contains("state=3") {
                media_playing = Some(true);
            } else if media_playing.is_none() && (trimmed.contains("state=2") || trimmed.contains("state=1")) {
                media_playing = Some(false);
            }
        }
    }

    FireTvAdbState {
        awake,
        current_package,
        media_playing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adb_packet_encoding_and_checksum() {
        let pkt = AdbPacket::new(CMD_CNXN, ADB_VERSION, ADB_MAX_DATA, b"host::\0".to_vec());
        let raw = pkt.encode();
        assert_eq!(raw.len(), 24 + 7);
        assert_eq!(&raw[0..4], b"CNXN");
        let len = u32::from_le_bytes(raw[12..16].try_into().unwrap());
        assert_eq!(len, 7);
        let cksum = u32::from_le_bytes(raw[16..20].try_into().unwrap());
        assert_eq!(cksum, AdbPacket::checksum(b"host::\0"));
        let magic = u32::from_le_bytes(raw[20..24].try_into().unwrap());
        assert_eq!(magic, CMD_CNXN ^ 0xffff_ffff);
    }

    #[test]
    fn mincrypt_pubkey_is_exact_524_bytes_and_n0inv_is_valid() {
        let kp = generate_adb_keypair().unwrap();
        assert!(kp.private_pem.contains("BEGIN PRIVATE KEY"));
        let b64_part = kp.public_android_b64.split_whitespace().next().unwrap();
        let decoded = BASE64_STANDARD.decode(b64_part).unwrap();
        assert_eq!(decoded.len(), 524);
        let words = u32::from_le_bytes(decoded[0..4].try_into().unwrap());
        assert_eq!(words, 64);
        let n0inv = u32::from_le_bytes(decoded[4..8].try_into().unwrap());
        let n0 = u32::from_le_bytes(decoded[8..12].try_into().unwrap());
        assert_eq!(n0.wrapping_mul(n0inv), u32::MAX);
        let exp = u32::from_le_bytes(decoded[520..524].try_into().unwrap());
        assert_eq!(exp, 65537);

        // Verify SHA-1 PKCS#1 v1.5 signing on a 20-byte ADB AUTH token
        let token = [0x42u8; 20];
        let sig = sign_adb_token(&kp.private_pem, &token).unwrap();
        assert_eq!(sig.len(), 256);
    }

    #[test]
    fn dumpsys_parser_extracts_awake_package_and_playback() {
        let sample = r#"
  mWakefulness=Awake
  Display Power: state=ON
---WIN---
  mCurrentFocus=Window{1a2b3c4 u0 com.netflix.ninja/com.netflix.ninja.MainActivity}
---MEDIA---
  state=PlaybackState {state=3, position=12345}
"#;
        let state = parse_dumpsys_state(sample);
        assert!(state.awake);
        assert_eq!(state.current_package.as_deref(), Some("com.netflix.ninja"));
        assert_eq!(state.media_playing, Some(true));
    }
}
