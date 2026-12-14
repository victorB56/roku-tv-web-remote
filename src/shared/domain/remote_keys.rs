use serde::{Deserialize, Serialize};

use crate::shared::domain::rca::{AppError, DiagnosticIncident};

/// Valid Roku ECP remote keys supported by the Hisense 40H4+ Roku TV.
/// Explicitly rejects `FindRemote` (unsupported on this hardware).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RemoteKey {
    Home,
    Rev,
    Fwd,
    Play,
    Pause,
    MediaPlay,
    Select,
    Left,
    Right,
    Down,
    Up,
    Back,
    InstantReplay,
    Info,
    Backspace,
    Search,
    Enter,
    VolumeDown,
    VolumeMute,
    VolumeUp,
    PowerOff,
    PowerOn,
    ChannelUp,
    ChannelDown,
    InputTuner,
    InputHDMI1,
    InputHDMI2,
    InputHDMI3,
    InputHDMI4,
    InputAV1,
}

impl RemoteKey {
    pub fn parse(raw: &str) -> Result<Self, AppError> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("FindRemote") {
            return Err(DiagnosticIncident::invalid_remote_key(
                trimmed,
                "La tecla FindRemote no está soportada en la Hisense Roku TV 40H4+.",
            )
            .into());
        }

        match trimmed.to_ascii_lowercase().as_str() {
            "home" => Ok(Self::Home),
            "rev" | "rewind" => Ok(Self::Rev),
            "fwd" | "fastforward" => Ok(Self::Fwd),
            "play" | "playpause" => Ok(Self::Play),
            "pause" => Ok(Self::Pause),
            "mediaplay" | "play_only" | "resume" => Ok(Self::MediaPlay),
            "select" | "ok" => Ok(Self::Select),
            "left" => Ok(Self::Left),
            "right" => Ok(Self::Right),
            "down" => Ok(Self::Down),
            "up" => Ok(Self::Up),
            "back" => Ok(Self::Back),
            "instantreplay" | "replay" => Ok(Self::InstantReplay),
            "info" | "star" | "*" => Ok(Self::Info),
            "backspace" => Ok(Self::Backspace),
            "search" => Ok(Self::Search),
            "enter" => Ok(Self::Enter),
            "volumedown" => Ok(Self::VolumeDown),
            "volumemute" | "mute" => Ok(Self::VolumeMute),
            "volumeup" => Ok(Self::VolumeUp),
            "poweroff" => Ok(Self::PowerOff),
            "poweron" => Ok(Self::PowerOn),
            "channelup" => Ok(Self::ChannelUp),
            "channeldown" => Ok(Self::ChannelDown),
            "inputtuner" => Ok(Self::InputTuner),
            "inputhdmi1" => Ok(Self::InputHDMI1),
            "inputhdmi2" => Ok(Self::InputHDMI2),
            "inputhdmi3" => Ok(Self::InputHDMI3),
            "inputhdmi4" => Ok(Self::InputHDMI4),
            "inputav1" => Ok(Self::InputAV1),
            _ => Err(DiagnosticIncident::invalid_remote_key(
                trimmed,
                "La tecla solicitada no pertenece al conjunto permitido de Roku ECP.",
            )
            .into()),
        }
    }

    pub fn as_ecp_str(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Rev => "Rev",
            Self::Fwd => "Fwd",
            Self::Play => "Play",
            Self::Pause => "Pause",
            Self::MediaPlay => "MediaPlay",
            Self::Select => "Select",
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Down => "Down",
            Self::Up => "Up",
            Self::Back => "Back",
            Self::InstantReplay => "InstantReplay",
            Self::Info => "Info",
            Self::Backspace => "Backspace",
            Self::Search => "Search",
            Self::Enter => "Enter",
            Self::VolumeDown => "VolumeDown",
            Self::VolumeMute => "VolumeMute",
            Self::VolumeUp => "VolumeUp",
            Self::PowerOff => "PowerOff",
            Self::PowerOn => "PowerOn",
            Self::ChannelUp => "ChannelUp",
            Self::ChannelDown => "ChannelDown",
            Self::InputTuner => "InputTuner",
            Self::InputHDMI1 => "InputHDMI1",
            Self::InputHDMI2 => "InputHDMI2",
            Self::InputHDMI3 => "InputHDMI3",
            Self::InputHDMI4 => "InputHDMI4",
            Self::InputAV1 => "InputAV1",
        }
    }
}

/// Encodes a single character as a Roku ECP `Lit_<UTF-8 percent-encoded>` keypress segment.
/// Preserves RFC-3986 unreserved ASCII characters (`A-Z`, `a-z`, `0-9`, `-`, `_`, `.`, `~`)
/// and percent-encodes spaces, symbols, and all UTF-8 multi-byte Spanish characters (`ñ`, `áéíóú`, `ü`, `¿¡`).
pub fn encode_lit_char(ch: char) -> String {
    let mut out = String::from("Lit_");
    let mut buf = [0u8; 4];
    let encoded = ch.encode_utf8(&mut buf);
    for &b in encoded.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

/// Encodes a full UTF-8 string into an ordered FIFO list of Roku ECP `Lit_...` keypress segments.
pub fn encode_text_to_lit_keys(text: &str) -> Vec<String> {
    text.chars().map(encode_lit_char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::domain::rca::RootCauseCode;

    #[test]
    fn rejects_find_remote_and_unknown_keys() {
        let err = RemoteKey::parse("FindRemote").unwrap_err();
        assert_eq!(err.incident().code, RootCauseCode::InvalidRemoteKey);

        let err2 = RemoteKey::parse("Power").unwrap_err();
        assert_eq!(err2.incident().code, RootCauseCode::InvalidRemoteKey);
    }

    #[test]
    fn parses_valid_keys_case_insensitively() {
        assert_eq!(RemoteKey::parse("up").unwrap(), RemoteKey::Up);
        assert_eq!(RemoteKey::parse("VolumeUp").unwrap(), RemoteKey::VolumeUp);
        assert_eq!(RemoteKey::parse("Info").unwrap().as_ecp_str(), "Info");
        assert_eq!(RemoteKey::parse("PowerOff").unwrap(), RemoteKey::PowerOff);
    }

    #[test]
    fn encodes_spanish_utf8_lit_characters() {
        assert_eq!(encode_lit_char('a'), "Lit_a");
        assert_eq!(encode_lit_char(' '), "Lit_%20");
        assert_eq!(encode_lit_char('ñ'), "Lit_%C3%B1");
        assert_eq!(encode_lit_char('Ñ'), "Lit_%C3%91");
        assert_eq!(encode_lit_char('á'), "Lit_%C3%A1");
        assert_eq!(encode_lit_char('é'), "Lit_%C3%A9");
        assert_eq!(encode_lit_char('í'), "Lit_%C3%AD");
        assert_eq!(encode_lit_char('ó'), "Lit_%C3%B3");
        assert_eq!(encode_lit_char('ú'), "Lit_%C3%BA");
        assert_eq!(encode_lit_char('ü'), "Lit_%C3%BC");
        assert_eq!(encode_lit_char('¿'), "Lit_%C2%BF");
        assert_eq!(encode_lit_char('¡'), "Lit_%C2%A1");
        assert_eq!(encode_lit_char('+'), "Lit_%2B");
    }

    #[test]
    fn encodes_spanish_phrase_fifo() {
        let keys = encode_text_to_lit_keys("¿Niño?");
        assert_eq!(
            keys,
            vec![
                "Lit_%C2%BF",
                "Lit_N",
                "Lit_i",
                "Lit_%C3%B1",
                "Lit_o",
                "Lit_%3F"
            ]
        );
    }
}
