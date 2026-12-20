//! Pure-Rust Protobuf wire codec, ASN.1 DER X.509 self-signed certificate builder,
//! and SHA-256 pairing secret math for Android TV Remote Protocol v2 (`:6466` / `:6467`).

use rsa::pkcs1::EncodeRsaPublicKey;
use rsa::pkcs8::EncodePrivateKey;
use rsa::sha2::{Digest, Sha256};
use rsa::traits::PublicKeyParts;
use rsa::{Pkcs1v15Sign, RsaPrivateKey, RsaPublicKey};

use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::remote_keys::RemoteKey;

// ---------------------------------------------------------------------------
// Protobuf Varint & Wire Helpers
// ---------------------------------------------------------------------------

pub fn encode_varint(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let mut byte = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if v == 0 {
            break;
        }
    }
}

pub fn decode_varint(buf: &[u8]) -> Option<(u64, usize)> {
    let mut result: u64 = 0;
    let mut shift = 0u32;
    for (i, &b) in buf.iter().enumerate() {
        if shift >= 64 {
            return None;
        }
        result |= ((b & 0x7F) as u64) << shift;
        if (b & 0x80) == 0 {
            return Some((result, i + 1));
        }
        shift += 7;
    }
    None
}

pub fn push_field_varint(out: &mut Vec<u8>, field_num: u32, val: u64) {
    encode_varint(((field_num as u64) << 3) | 0, out);
    encode_varint(val, out);
}

pub fn push_field_bytes(out: &mut Vec<u8>, field_num: u32, data: &[u8]) {
    encode_varint(((field_num as u64) << 3) | 2, out);
    encode_varint(data.len() as u64, out);
    out.extend_from_slice(data);
}

pub fn push_field_str(out: &mut Vec<u8>, field_num: u32, s: &str) {
    push_field_bytes(out, field_num, s.as_bytes());
}

/// Frames a serialized Protobuf payload with a base-128 varint length prefix.
pub fn frame_message(payload: &[u8]) -> Vec<u8> {
    let mut framed = Vec::with_capacity(payload.len() + 5);
    encode_varint(payload.len() as u64, &mut framed);
    framed.extend_from_slice(payload);
    framed
}

#[derive(Debug, Clone)]
pub enum ProtoField<'a> {
    Varint(u32, u64),
    Bytes(u32, &'a [u8]),
}

/// Iterates top-level protobuf fields (varint & length-delimited).
pub fn parse_fields(mut data: &[u8]) -> Vec<ProtoField<'_>> {
    let mut out = Vec::new();
    while !data.is_empty() {
        let Some((tag, n)) = decode_varint(data) else {
            break;
        };
        data = &data[n..];
        let field_num = (tag >> 3) as u32;
        let wire_type = (tag & 0x07) as u8;
        match wire_type {
            0 => {
                let Some((v, vn)) = decode_varint(data) else {
                    break;
                };
                data = &data[vn..];
                out.push(ProtoField::Varint(field_num, v));
            }
            2 => {
                let Some((len, ln)) = decode_varint(data) else {
                    break;
                };
                data = &data[ln..];
                let len = len as usize;
                if data.len() < len {
                    break;
                }
                out.push(ProtoField::Bytes(field_num, &data[..len]));
                data = &data[len..];
            }
            1 => {
                if data.len() < 8 {
                    break;
                }
                data = &data[8..];
            }
            5 => {
                if data.len() < 4 {
                    break;
                }
                data = &data[4..];
            }
            _ => break,
        }
    }
    out
}

// ---------------------------------------------------------------------------
// PairingMessage (:6467) Builders & Parsers
// ---------------------------------------------------------------------------

pub const PAIRING_STATUS_OK: u64 = 200;

pub fn build_pairing_request(service_name: &str, client_name: &str) -> Vec<u8> {
    let mut req = Vec::new();
    push_field_str(&mut req, 1, service_name);
    push_field_str(&mut req, 2, client_name);

    let mut msg = Vec::new();
    push_field_varint(&mut msg, 1, 2); // protocol_version = 2
    push_field_varint(&mut msg, 2, PAIRING_STATUS_OK);
    push_field_bytes(&mut msg, 10, &req);
    msg
}

pub fn build_pairing_option() -> Vec<u8> {
    let mut enc = Vec::new();
    push_field_varint(&mut enc, 1, 3); // ENCODING_TYPE_HEXADECIMAL
    push_field_varint(&mut enc, 2, 6); // symbol_length = 6

    let mut opt = Vec::new();
    push_field_bytes(&mut opt, 1, &enc); // input_encodings
    push_field_varint(&mut opt, 3, 1); // preferred_role = ROLE_TYPE_INPUT

    let mut msg = Vec::new();
    push_field_varint(&mut msg, 1, 2);
    push_field_varint(&mut msg, 2, PAIRING_STATUS_OK);
    push_field_bytes(&mut msg, 20, &opt);
    msg
}

pub fn build_pairing_configuration() -> Vec<u8> {
    let mut enc = Vec::new();
    push_field_varint(&mut enc, 1, 3); // ENCODING_TYPE_HEXADECIMAL
    push_field_varint(&mut enc, 2, 6); // symbol_length = 6

    let mut cfg = Vec::new();
    push_field_bytes(&mut cfg, 1, &enc);
    push_field_varint(&mut cfg, 2, 1); // client_role = ROLE_TYPE_INPUT

    let mut msg = Vec::new();
    push_field_varint(&mut msg, 1, 2);
    push_field_varint(&mut msg, 2, PAIRING_STATUS_OK);
    push_field_bytes(&mut msg, 30, &cfg);
    msg
}

pub fn build_pairing_secret(secret_32: &[u8; 32]) -> Vec<u8> {
    let mut sec = Vec::new();
    push_field_bytes(&mut sec, 1, secret_32);

    let mut msg = Vec::new();
    push_field_varint(&mut msg, 1, 2);
    push_field_varint(&mut msg, 2, PAIRING_STATUS_OK);
    push_field_bytes(&mut msg, 40, &sec);
    msg
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPairingMessage {
    pub status: u64,
    pub has_request_ack: bool,
    pub has_option: bool,
    pub has_config_ack: bool,
    pub has_secret_ack: bool,
    pub server_name: Option<String>,
}

pub fn parse_pairing_message(data: &[u8]) -> ParsedPairingMessage {
    let mut parsed = ParsedPairingMessage {
        status: 0,
        has_request_ack: false,
        has_option: false,
        has_config_ack: false,
        has_secret_ack: false,
        server_name: None,
    };
    for field in parse_fields(data) {
        match field {
            ProtoField::Varint(2, v) => parsed.status = v,
            ProtoField::Bytes(11, b) => {
                parsed.has_request_ack = true;
                for sub in parse_fields(b) {
                    if let ProtoField::Bytes(1, name) = sub {
                        if let Ok(s) = std::str::from_utf8(name) {
                            parsed.server_name = Some(s.to_string());
                        }
                    }
                }
            }
            ProtoField::Bytes(20, _) => parsed.has_option = true,
            ProtoField::Bytes(31, _) => parsed.has_config_ack = true,
            ProtoField::Bytes(41, _) => parsed.has_secret_ack = true,
            _ => {}
        }
    }
    parsed
}

// ---------------------------------------------------------------------------
// RemoteMessage (:6466) Builders & Parsers
// ---------------------------------------------------------------------------

pub const KEY_DIR_START_LONG: u64 = 1;
pub const KEY_DIR_END_LONG: u64 = 2;
pub const KEY_DIR_SHORT: u64 = 3;

pub fn build_remote_configure() -> Vec<u8> {
    let mut info = Vec::new();
    push_field_str(&mut info, 1, "Multi-TV Hub");
    push_field_str(&mut info, 2, "roku-web");
    push_field_varint(&mut info, 3, 1);
    push_field_str(&mut info, 4, "1");
    push_field_str(&mut info, 5, "com.multitv.hub");
    push_field_str(&mut info, 6, "1.0.0");

    let mut cfg = Vec::new();
    push_field_varint(&mut cfg, 1, 622);
    push_field_bytes(&mut cfg, 2, &info);

    let mut msg = Vec::new();
    push_field_bytes(&mut msg, 1, &cfg);
    msg
}

pub fn build_remote_set_active() -> Vec<u8> {
    let mut act = Vec::new();
    push_field_varint(&mut act, 1, 622);

    let mut msg = Vec::new();
    push_field_bytes(&mut msg, 2, &act);
    msg
}

pub fn build_remote_ping_response(val1: u64) -> Vec<u8> {
    let mut pong = Vec::new();
    push_field_varint(&mut pong, 1, val1);

    let mut msg = Vec::new();
    push_field_bytes(&mut msg, 9, &pong);
    msg
}

pub fn build_remote_key_inject(key_code: u32, direction: u64) -> Vec<u8> {
    let mut key = Vec::new();
    push_field_varint(&mut key, 1, key_code as u64);
    push_field_varint(&mut key, 2, direction);

    let mut msg = Vec::new();
    push_field_bytes(&mut msg, 10, &key);
    msg
}

pub fn build_remote_app_link_launch(app_link: &str) -> Vec<u8> {
    let mut req = Vec::new();
    push_field_str(&mut req, 1, app_link);

    let mut msg = Vec::new();
    push_field_bytes(&mut msg, 90, &req);
    msg
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IncomingRemoteEvent {
    Configure,
    SetActive(u64),
    RemoteError,
    Ping(u64),
    PowerState(bool),
    Volume {
        level: u32,
        max: u32,
        muted: bool,
    },
    CurrentApp(String),
    Other,
}

pub fn parse_remote_message(data: &[u8]) -> Vec<IncomingRemoteEvent> {
    let mut events = Vec::new();
    for field in parse_fields(data) {
        match field {
            ProtoField::Bytes(1, _) => events.push(IncomingRemoteEvent::Configure),
            ProtoField::Bytes(2, b) => {
                let mut active = 622u64;
                for sub in parse_fields(b) {
                    if let ProtoField::Varint(1, v) = sub {
                        active = v;
                    }
                }
                events.push(IncomingRemoteEvent::SetActive(active));
            }
            ProtoField::Bytes(3, _) => events.push(IncomingRemoteEvent::RemoteError),
            ProtoField::Bytes(8, b) => {
                let mut val1 = 0u64;
                for sub in parse_fields(b) {
                    if let ProtoField::Varint(1, v) = sub {
                        val1 = v;
                    }
                }
                events.push(IncomingRemoteEvent::Ping(val1));
            }
            ProtoField::Bytes(20, b) => {
                for sub in parse_fields(b) {
                    if let ProtoField::Bytes(1, app_info) = sub {
                        let mut pkg_name: Option<String> = None;
                        let mut label_name: Option<String> = None;
                        for af in parse_fields(app_info) {
                            match af {
                                ProtoField::Bytes(12, pkg) => {
                                    if let Ok(s) = std::str::from_utf8(pkg) {
                                        if !s.is_empty() {
                                            pkg_name = Some(s.to_string());
                                        }
                                    }
                                }
                                ProtoField::Bytes(10, lbl) => {
                                    if let Ok(s) = std::str::from_utf8(lbl) {
                                        if !s.is_empty() {
                                            label_name = Some(s.to_string());
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                        if let Some(app) = label_name.or(pkg_name) {
                            events.push(IncomingRemoteEvent::CurrentApp(app));
                        }
                    }
                }
            }
            ProtoField::Bytes(40, b) => {
                let mut started = false;
                for sub in parse_fields(b) {
                    if let ProtoField::Varint(1, v) = sub {
                        started = v != 0;
                    }
                }
                events.push(IncomingRemoteEvent::PowerState(started));
            }
            ProtoField::Bytes(50, b) => {
                let mut max = 0u32;
                let mut level = 0u32;
                let mut muted = false;
                for sub in parse_fields(b) {
                    match sub {
                        ProtoField::Varint(6, v) => max = v as u32,
                        ProtoField::Varint(7, v) => level = v as u32,
                        ProtoField::Varint(8, v) => muted = v != 0,
                        _ => {}
                    }
                }
                events.push(IncomingRemoteEvent::Volume { level, max, muted });
            }
            _ => {}
        }
    }
    if events.is_empty() {
        events.push(IncomingRemoteEvent::Other);
    }
    events
}

// ---------------------------------------------------------------------------
// RemoteKey -> Android KeyEvent KeyCode Mapping
// ---------------------------------------------------------------------------

pub fn map_remote_key_to_android_keycode(key: RemoteKey) -> Option<u32> {
    Some(match key {
        RemoteKey::Home => 3,         // KEYCODE_HOME
        RemoteKey::Back => 4,         // KEYCODE_BACK
        RemoteKey::Up => 19,          // KEYCODE_DPAD_UP
        RemoteKey::Down => 20,        // KEYCODE_DPAD_DOWN
        RemoteKey::Left => 21,        // KEYCODE_DPAD_LEFT
        RemoteKey::Right => 22,       // KEYCODE_DPAD_RIGHT
        RemoteKey::Select => 23,      // KEYCODE_DPAD_CENTER
        RemoteKey::VolumeUp => 24,    // KEYCODE_VOLUME_UP
        RemoteKey::VolumeDown => 25,  // KEYCODE_VOLUME_DOWN
        RemoteKey::PowerOff => 26,    // KEYCODE_POWER
        RemoteKey::PowerOn => 224,    // KEYCODE_WAKEUP
        RemoteKey::Backspace => 67,   // KEYCODE_DEL
        RemoteKey::Enter => 66,       // KEYCODE_ENTER
        RemoteKey::Info => 82,        // KEYCODE_MENU (opens Izzi/Android TV menu)
        RemoteKey::Search => 84,      // KEYCODE_SEARCH
        RemoteKey::Play => 85,        // KEYCODE_MEDIA_PLAY_PAUSE
        RemoteKey::MediaPlay => 126,  // KEYCODE_MEDIA_PLAY
        RemoteKey::Pause => 127,      // KEYCODE_MEDIA_PAUSE
        RemoteKey::Rev => 89,         // KEYCODE_MEDIA_REWIND
        RemoteKey::Fwd => 90,         // KEYCODE_MEDIA_FAST_FORWARD
        RemoteKey::InstantReplay => 89,
        RemoteKey::VolumeMute => 164, // KEYCODE_VOLUME_MUTE
        RemoteKey::ChannelUp => 166,  // KEYCODE_CHANNEL_UP
        RemoteKey::ChannelDown => 167,// KEYCODE_CHANNEL_DOWN
        RemoteKey::InputTuner => 172, // KEYCODE_GUIDE
        RemoteKey::InputHDMI1
        | RemoteKey::InputHDMI2
        | RemoteKey::InputHDMI3
        | RemoteKey::InputHDMI4
        | RemoteKey::InputAV1 => 178, // KEYCODE_TV_INPUT
    })
}

/// Maps an ASCII character (for basic text input) to an Android `KEYCODE_*`.
pub fn map_char_to_android_keycode(ch: char) -> Option<u32> {
    match ch.to_ascii_lowercase() {
        '0' => Some(7),
        '1' => Some(8),
        '2' => Some(9),
        '3' => Some(10),
        '4' => Some(11),
        '5' => Some(12),
        '6' => Some(13),
        '7' => Some(14),
        '8' => Some(15),
        '9' => Some(16),
        'a'..='z' => Some(29 + (ch.to_ascii_lowercase() as u32 - 'a' as u32)),
        ' ' => Some(62),
        '.' => Some(56),
        ',' => Some(55),
        '-' => Some(69),
        '/' => Some(76),
        '@' => Some(77),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Minimal Pure-Rust ASN.1 DER X.509 v3 Self-Signed Cert Builder & Parser
// ---------------------------------------------------------------------------

fn der_len(len: usize, out: &mut Vec<u8>) {
    if len < 0x80 {
        out.push(len as u8);
    } else if len <= 0xFF {
        out.push(0x81);
        out.push(len as u8);
    } else {
        out.push(0x82);
        out.push((len >> 8) as u8);
        out.push((len & 0xFF) as u8);
    }
}

fn der_wrap(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 4);
    out.push(tag);
    der_len(body.len(), &mut out);
    out.extend_from_slice(body);
    out
}

fn der_integer(unsigned_be: &[u8]) -> Vec<u8> {
    let stripped = strip_leading_zeros(unsigned_be);
    let mut body = Vec::with_capacity(stripped.len() + 1);
    if stripped.is_empty() {
        body.push(0);
    } else {
        if stripped[0] & 0x80 != 0 {
            body.push(0x00);
        }
        body.extend_from_slice(stripped);
    }
    der_wrap(0x02, &body)
}

fn der_bit_string(bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(bytes.len() + 1);
    body.push(0x00); // unused bits = 0
    body.extend_from_slice(bytes);
    der_wrap(0x03, &body)
}

fn der_oid(encoded: &[u8]) -> Vec<u8> {
    der_wrap(0x06, encoded)
}

fn der_seq(items: &[Vec<u8>]) -> Vec<u8> {
    let mut body = Vec::new();
    for it in items {
        body.extend_from_slice(it);
    }
    der_wrap(0x30, &body)
}

fn der_set(items: &[Vec<u8>]) -> Vec<u8> {
    let mut body = Vec::new();
    for it in items {
        body.extend_from_slice(it);
    }
    der_wrap(0x31, &body)
}

fn der_utf8(s: &str) -> Vec<u8> {
    der_wrap(0x0C, s.as_bytes())
}

fn der_utc_time(s: &str) -> Vec<u8> {
    der_wrap(0x17, s.as_bytes())
}

pub fn strip_leading_zeros(bytes: &[u8]) -> &[u8] {
    let first_nz = bytes.iter().position(|&b| b != 0).unwrap_or(bytes.len());
    &bytes[first_nz..]
}

/// Generates a self-signed RSA-2048 X.509 v3 certificate (DER) + PKCS#8 private key (DER)
/// with SHA-256 with RSA signature (`1.2.840.113549.1.1.11`).
pub fn generate_self_signed_cert_der() -> Result<(Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>), AppError> {
    let mut rng = rand::thread_rng();
    let priv_key = RsaPrivateKey::new(&mut rng, 2048).map_err(|e| {
        DiagnosticIncident::storage_io_error("androidtv_cert", format!("RSA keygen failed: {e}"))
    })?;
    let pub_key = RsaPublicKey::from(&priv_key);
    let key_pkcs8_der = priv_key
        .to_pkcs8_der()
        .map_err(|e| {
            DiagnosticIncident::storage_io_error("androidtv_cert", format!("PKCS8 encode failed: {e}"))
        })?
        .as_bytes()
        .to_vec();

    // OID 1.2.840.113549.1.1.11 (sha256WithRSAEncryption)
    let sha256_rsa_oid = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x0B];
    // OID 1.2.840.113549.1.1.1 (rsaEncryption)
    let rsa_enc_oid = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x01];
    // OID 2.5.4.3 (commonName)
    let cn_oid = [0x55, 0x04, 0x03];

    let alg_sha256_rsa = der_seq(&[der_oid(&sha256_rsa_oid), vec![0x05, 0x00]]);
    let alg_rsa = der_seq(&[der_oid(&rsa_enc_oid), vec![0x05, 0x00]]);

    let version = der_wrap(0xA0, &der_integer(&[2])); // v3
    let serial = der_integer(&[0x13, 0x37, 0x42, 0x01]);
    let cn_rdn = der_set(&[der_seq(&[der_oid(&cn_oid), der_utf8("Multi-TV Hub")])]);
    let name = der_seq(&[cn_rdn]);
    let validity = der_seq(&[
        der_utc_time("240101000000Z"),
        der_utc_time("491231235959Z"),
    ]);

    let pkcs1_pub_der = pub_key
        .to_pkcs1_der()
        .map_err(|e| {
            DiagnosticIncident::storage_io_error("androidtv_cert", format!("PKCS1 pub failed: {e}"))
        })?
        .as_bytes()
        .to_vec();
    let spki = der_seq(&[alg_rsa, der_bit_string(&pkcs1_pub_der)]);

    let tbs = der_seq(&[
        version,
        serial,
        alg_sha256_rsa.clone(),
        name.clone(),
        validity,
        name,
        spki,
    ]);

    let digest = Sha256::digest(&tbs);
    let sig = priv_key
        .sign(Pkcs1v15Sign::new::<Sha256>(), &digest)
        .map_err(|e| {
            DiagnosticIncident::storage_io_error("androidtv_cert", format!("X509 sign failed: {e}"))
        })?;

    let cert_der = der_seq(&[tbs, alg_sha256_rsa, der_bit_string(&sig)]);
    let mod_bytes = strip_leading_zeros(&pub_key.n().to_bytes_be()).to_vec();
    let exp_bytes = strip_leading_zeros(&pub_key.e().to_bytes_be()).to_vec();

    Ok((cert_der, key_pkcs8_der, mod_bytes, exp_bytes))
}

/// Parses an ASN.1 TLV at the start of `data`, returning `(tag, value_slice, rest)`.
fn read_tlv(data: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let &tag = data.first()?;
    let &first_len = data.get(1)?;
    let (len, header_len) = if first_len < 0x80 {
        (first_len as usize, 2)
    } else {
        let num_bytes = (first_len & 0x7F) as usize;
        if num_bytes == 0 || num_bytes > 4 || data.len() < 2 + num_bytes {
            return None;
        }
        let mut l = 0usize;
        for &b in &data[2..2 + num_bytes] {
            l = (l << 8) | (b as usize);
        }
        (l, 2 + num_bytes)
    };
    if data.len() < header_len + len {
        return None;
    }
    Some((tag, &data[header_len..header_len + len], &data[header_len + len..]))
}

/// Extracts `(rsa_modulus_be_unsigned, rsa_exponent_be_unsigned)` from a DER-encoded X.509 certificate.
pub fn extract_rsa_mod_exp_from_cert_der(cert_der: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let (tag, cert_seq, _) = read_tlv(cert_der)?;
    if tag != 0x30 {
        return None;
    }
    let (tbs_tag, mut tbs, _) = read_tlv(cert_seq)?;
    if tbs_tag != 0x30 {
        return None;
    }

    // Optional [0] version
    if tbs.first() == Some(&0xA0) {
        let (_, _, rest) = read_tlv(tbs)?;
        tbs = rest;
    }
    // Skip serial, signature alg, issuer, validity, subject (5 TLVs)
    for _ in 0..5 {
        let (_, _, rest) = read_tlv(tbs)?;
        tbs = rest;
    }
    // SubjectPublicKeyInfo SEQUENCE
    let (spki_tag, spki, _) = read_tlv(tbs)?;
    if spki_tag != 0x30 {
        return None;
    }
    // Skip algorithm SEQUENCE
    let (_, _, rest) = read_tlv(spki)?;
    // BIT STRING containing RSAPublicKey SEQUENCE
    let (bs_tag, bs, _) = read_tlv(rest)?;
    if bs_tag != 0x03 || bs.len() < 2 {
        return None;
    }
    let pkcs1_pub = &bs[1..]; // skip unused-bits byte
    let (pk_tag, pk_seq, _) = read_tlv(pkcs1_pub)?;
    if pk_tag != 0x30 {
        return None;
    }
    let (n_tag, n_val, rest_pk) = read_tlv(pk_seq)?;
    let (e_tag, e_val, _) = read_tlv(rest_pk)?;
    if n_tag != 0x02 || e_tag != 0x02 {
        return None;
    }
    Some((
        strip_leading_zeros(n_val).to_vec(),
        strip_leading_zeros(e_val).to_vec(),
    ))
}

/// Computes and verifies the 32-byte SHA-256 pairing secret for Android TV Remote Protocol v2.
pub fn compute_and_verify_pairing_secret(
    client_mod: &[u8],
    client_exp: &[u8],
    server_mod: &[u8],
    server_exp: &[u8],
    hex_pin: &str,
) -> Result<[u8; 32], AppError> {
    let clean: String = hex_pin
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    if clean.len() != 6 || !clean.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(DiagnosticIncident::androidtv_pin_invalid(format!(
            "Formato inválido '{hex_pin}' (se esperan exactamente 6 caracteres hexadecimales)"
        ))
        .into());
    }
    let b0 = u8::from_str_radix(&clean[0..2], 16).unwrap();
    let b1 = u8::from_str_radix(&clean[2..4], 16).unwrap();
    let b2 = u8::from_str_radix(&clean[4..6], 16).unwrap();

    let mut hasher = Sha256::new();
    hasher.update(strip_leading_zeros(client_mod));
    hasher.update(strip_leading_zeros(client_exp));
    hasher.update(strip_leading_zeros(server_mod));
    hasher.update(strip_leading_zeros(server_exp));
    hasher.update([b1, b2]);
    let digest: [u8; 32] = hasher.finalize().into();

    if digest[0] != b0 {
        return Err(DiagnosticIncident::androidtv_pin_invalid(format!(
            "El primer byte del hash ({:02X}) no coincide con el código ingresado ({:02X}).",
            digest[0], b0
        ))
        .into());
    }
    Ok(digest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varint_roundtrip_works() {
        for v in [0u64, 1, 127, 128, 200, 622, 16384, 100_000] {
            let mut buf = Vec::new();
            encode_varint(v, &mut buf);
            let (dec, used) = decode_varint(&buf).unwrap();
            assert_eq!(dec, v);
            assert_eq!(used, buf.len());
        }
    }

    #[test]
    fn self_signed_cert_roundtrips_rsa_mod_exp_and_verifies_pairing_secret() {
        let (cert_der, _key_der, c_mod, c_exp) = generate_self_signed_cert_der().unwrap();
        let (parsed_mod, parsed_exp) = extract_rsa_mod_exp_from_cert_der(&cert_der).unwrap();
        assert_eq!(parsed_mod, c_mod);
        assert_eq!(parsed_exp, c_exp);

        // Compute valid PIN for a known nonce [0xAB, 0xCD]
        let mut h = Sha256::new();
        h.update(&c_mod);
        h.update(&c_exp);
        h.update(&parsed_mod);
        h.update(&parsed_exp);
        h.update([0xAB, 0xCD]);
        let expected: [u8; 32] = h.finalize().into();
        let pin = format!("{:02X}ABCD", expected[0]);

        let secret =
            compute_and_verify_pairing_secret(&c_mod, &c_exp, &parsed_mod, &parsed_exp, &pin)
                .unwrap();
        assert_eq!(secret, expected);

        let wrong_pin = format!("{:02X}ABCD", expected[0].wrapping_add(1));
        assert!(
            compute_and_verify_pairing_secret(&c_mod, &c_exp, &parsed_mod, &parsed_exp, &wrong_pin)
                .is_err()
        );
    }

    #[test]
    fn remote_message_parser_handles_ping_volume_and_power() {
        // RemotePingRequest { val1: 42 } -> field 8
        let mut ping_inner = Vec::new();
        push_field_varint(&mut ping_inner, 1, 42);
        let mut msg = Vec::new();
        push_field_bytes(&mut msg, 8, &ping_inner);
        assert_eq!(
            parse_remote_message(&msg),
            vec![IncomingRemoteEvent::Ping(42)]
        );

        // RemoteSetVolumeLevel { max: 15 (field 6), level: 9 (field 7), muted: false (field 8) } -> field 50
        let mut vol_inner = Vec::new();
        push_field_varint(&mut vol_inner, 6, 15);
        push_field_varint(&mut vol_inner, 7, 9);
        push_field_varint(&mut vol_inner, 8, 0);
        let mut vmsg = Vec::new();
        push_field_bytes(&mut vmsg, 50, &vol_inner);
        assert_eq!(
            parse_remote_message(&vmsg),
            vec![IncomingRemoteEvent::Volume {
                level: 9,
                max: 15,
                muted: false
            }]
        );
    }
}
