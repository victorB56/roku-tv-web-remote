use serde::{Deserialize, Serialize};
use url::Url;

use crate::shared::domain::rca::{AppError, DiagnosticIncident};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppKind {
    App,
    TvInput,
    Other(String),
}

impl AppKind {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(str::trim) {
            Some("appl") => Self::App,
            Some("tvin") => Self::TvInput,
            Some(other) if !other.is_empty() => Self::Other(other.to_string()),
            _ => Self::App,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppInfo {
    pub id: String,
    pub raw_name: String,
    pub name: String,
    pub kind: AppKind,
    pub version: Option<String>,
    pub icon_url: String,
    pub is_favorite: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveApp {
    pub id: Option<String>,
    pub name: String,
    pub kind: Option<AppKind>,
    #[serde(default)]
    pub app_type: Option<String>,
    #[serde(default)]
    pub ui_location: Option<String>,
}

impl ActiveApp {
    /// Returns `true` when Roku is on the Home screen:
    /// - `<app>Roku</app>` without an `id` attribute (older Roku OS), or
    /// - `<app id="562859" type="home" ui-location="home">Roku Dynamic Menu</app>` (Roku OS 16+).
    pub fn is_roku_home(&self) -> bool {
        let id_empty = self
            .id
            .as_deref()
            .map(str::trim)
            .is_none_or(str::is_empty);
        let type_is_home = self
            .app_type
            .as_deref()
            .is_some_and(|t| t.trim().eq_ignore_ascii_case("home"));
        let loc_is_home = self
            .ui_location
            .as_deref()
            .is_some_and(|u| u.trim().eq_ignore_ascii_case("home"));
        let name_trimmed = self.name.trim();
        let name_is_home = name_trimmed.eq_ignore_ascii_case("Roku")
            || name_trimmed.eq_ignore_ascii_case("Roku Dynamic Menu");

        id_empty || type_is_home || loc_is_home || name_is_home
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TvChannel {
    pub number: String,
    pub name: String,
    pub channel_type: Option<String>,
    pub user_hidden: bool,
    pub user_favorite: bool,
}

/// Normalizes Roku app/input labels:
/// - Strips non-breaking spaces (`\u{00a0}`) and collapses repeated whitespace.
/// - Disambiguates `tvinput.hdmi2` / `tvinput.hdmi3` (and other HDMI ports) when labeled `"Amazon Fire T"` or custom names.
pub struct InputNormalizer;

impl InputNormalizer {
    pub fn clean_whitespace(raw: &str) -> String {
        raw.replace('\u{00a0}', " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn normalize_name(id: &str, kind: &AppKind, raw_name: &str) -> String {
        let cleaned = Self::clean_whitespace(raw_name);
        if !matches!(kind, AppKind::TvInput) {
            return cleaned;
        }

        let id_lower = id.trim().to_ascii_lowercase();
        if let Some(port_num) = id_lower.strip_prefix("tvinput.hdmi") {
            let port_label = format!("HDMI {}", port_num.trim());
            if cleaned.is_empty() || cleaned.eq_ignore_ascii_case(&port_label) {
                return port_label;
            }
            if cleaned
                .to_ascii_lowercase()
                .starts_with(&port_label.to_ascii_lowercase())
            {
                return cleaned;
            }
            return format!("{port_label} · {cleaned}");
        }

        match id_lower.as_str() {
            "tvinput.av1" => {
                if cleaned.is_empty() || cleaned.eq_ignore_ascii_case("AV") {
                    "AV".to_string()
                } else {
                    format!("AV · {cleaned}")
                }
            }
            "tvinput.dtv" => {
                if cleaned.is_empty() {
                    "TV Antena (DTV)".to_string()
                } else {
                    cleaned
                }
            }
            _ => cleaned,
        }
    }

    pub fn build_app_info(
        id: String,
        raw_name: String,
        kind: AppKind,
        version: Option<String>,
    ) -> AppInfo {
        let name = Self::normalize_name(&id, &kind, &raw_name);
        let icon_url = format!("/api/icons/{id}");
        AppInfo {
            id,
            raw_name,
            name,
            kind,
            version,
            icon_url,
            is_favorite: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeepLinkTarget {
    pub provider: String,
    pub app_id: String,
    pub content_id: String,
    pub media_type: String,
}

impl DeepLinkTarget {
    pub fn to_launch_params(&self) -> Vec<(String, String)> {
        vec![
            ("contentId".to_string(), self.content_id.clone()),
            ("mediaType".to_string(), self.media_type.clone()),
        ]
    }
}

/// Extracts Roku Channel Store `app_id`, `content_id`, and `media_type` from user-pasted URLs
/// for YouTube, Netflix, Prime Video, Disney+, and Spotify.
pub fn parse_deep_link(raw_url: &str) -> Result<DeepLinkTarget, AppError> {
    let trimmed = raw_url.trim();
    let parsed = Url::parse(trimmed).map_err(|e| {
        AppError::from(DiagnosticIncident::unsupported_deep_link(
            trimmed,
            format!("URL inválida: {e}"),
        ))
    })?;

    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    let segments: Vec<&str> = parsed
        .path_segments()
        .map(|s| s.filter(|seg| !seg.is_empty()).collect())
        .unwrap_or_default();

    // 1. YouTube (Roku app_id = 837)
    if host == "youtu.be" || host.ends_with("youtube.com") || host.ends_with("youtube-nocookie.com") {
        if host == "youtu.be" {
            if let Some(id) = segments.first() {
                return Ok(DeepLinkTarget {
                    provider: "youtube".to_string(),
                    app_id: "837".to_string(),
                    content_id: (*id).to_string(),
                    media_type: "movie".to_string(),
                });
            }
        }
        if let Some((_, v)) = parsed.query_pairs().find(|(k, _)| k == "v") {
            if !v.is_empty() {
                return Ok(DeepLinkTarget {
                    provider: "youtube".to_string(),
                    app_id: "837".to_string(),
                    content_id: v.into_owned(),
                    media_type: "movie".to_string(),
                });
            }
        }
        if segments.len() >= 2 && matches!(segments[0], "shorts" | "live" | "embed") {
            let media_type = match segments[0] {
                "shorts" => "shortFormVideo",
                "live" => "live",
                _ => "movie",
            };
            return Ok(DeepLinkTarget {
                provider: "youtube".to_string(),
                app_id: "837".to_string(),
                content_id: segments[1].to_string(),
                media_type: media_type.to_string(),
            });
        }
        return Err(DiagnosticIncident::unsupported_deep_link(
            trimmed,
            "No se encontró el ID de video de YouTube (?v=, /shorts/, /live/ o youtu.be/).",
        )
        .into());
    }

    // 2. Netflix (Roku app_id = 12)
    if host.ends_with("netflix.com") {
        if segments.len() >= 2 && matches!(segments[0], "watch" | "title") {
            let id = segments[1];
            if id.chars().all(|c| c.is_ascii_digit()) {
                return Ok(DeepLinkTarget {
                    provider: "netflix".to_string(),
                    app_id: "12".to_string(),
                    content_id: id.to_string(),
                    media_type: "movie".to_string(),
                });
            }
        }
        return Err(DiagnosticIncident::unsupported_deep_link(
            trimmed,
            "Se esperaba /watch/<id> o /title/<id> en netflix.com.",
        )
        .into());
    }

    // 3. Prime Video (Roku app_id = 13)
    if host.ends_with("primevideo.com") || host.ends_with("amazon.com") || host.ends_with("amazon.com.mx") {
        if let Some(pos) = segments.iter().position(|&s| s == "detail" || s == "dp") {
            if let Some(asin) = segments.get(pos + 1) {
                return Ok(DeepLinkTarget {
                    provider: "prime_video".to_string(),
                    app_id: "13".to_string(),
                    content_id: (*asin).to_string(),
                    media_type: "movie".to_string(),
                });
            }
        }
        return Err(DiagnosticIncident::unsupported_deep_link(
            trimmed,
            "No se encontró el identificador ASIN (/detail/<id> o /dp/<id>) de Prime Video.",
        )
        .into());
    }

    // 4. Disney+ (Roku app_id = 291097)
    if host.ends_with("disneyplus.com") {
        if let Some(pos) = segments.iter().position(|&s| s == "video") {
            if let Some(id) = segments.get(pos + 1) {
                return Ok(DeepLinkTarget {
                    provider: "disney_plus".to_string(),
                    app_id: "291097".to_string(),
                    content_id: (*id).to_string(),
                    media_type: "movie".to_string(),
                });
            }
        }
        if let Some(pos) = segments.iter().position(|&s| s == "movies" || s == "series") {
            if let Some(id) = segments.get(pos + 2) {
                let media_type = if segments[pos] == "series" {
                    "series"
                } else {
                    "movie"
                };
                return Ok(DeepLinkTarget {
                    provider: "disney_plus".to_string(),
                    app_id: "291097".to_string(),
                    content_id: (*id).to_string(),
                    media_type: media_type.to_string(),
                });
            }
        }
        return Err(DiagnosticIncident::unsupported_deep_link(
            trimmed,
            "No se encontró el ID de contenido en el enlace de Disney+.",
        )
        .into());
    }

    // 5. Spotify (Roku app_id = 22297)
    if host.ends_with("spotify.com") {
        // Optional locale segment like /intl-es/track/<id>
        let mut idx = 0;
        if segments.first().is_some_and(|s| s.starts_with("intl-")) {
            idx = 1;
        }
        if segments.len() >= idx + 2
            && matches!(
                segments[idx],
                "track" | "album" | "playlist" | "artist" | "episode" | "show"
            )
        {
            let kind = segments[idx];
            let id = segments[idx + 1];
            return Ok(DeepLinkTarget {
                provider: "spotify".to_string(),
                app_id: "22297".to_string(),
                content_id: format!("spotify:{kind}:{id}"),
                media_type: kind.to_string(),
            });
        }
        return Err(DiagnosticIncident::unsupported_deep_link(
            trimmed,
            "Se esperaba un enlace de track, album, playlist, artist o episode de Spotify.",
        )
        .into());
    }

    Err(DiagnosticIncident::unsupported_deep_link(
        trimmed,
        format!("Proveedor '{host}' no soportado."),
    )
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::domain::rca::RootCauseCode;

    #[test]
    fn normalizer_strips_nbsp_and_disambiguates_fire_tv_hdmi() {
        let h2 = InputNormalizer::normalize_name(
            "tvinput.hdmi2",
            &AppKind::TvInput,
            "Amazon\u{00a0}Fire\u{00a0}T",
        );
        let h3 = InputNormalizer::normalize_name(
            "tvinput.hdmi3",
            &AppKind::TvInput,
            "Amazon Fire T",
        );
        let h1 = InputNormalizer::normalize_name(
            "tvinput.hdmi1",
            &AppKind::TvInput,
            "HDMI\u{00a0}1",
        );
        assert_eq!(h2, "HDMI 2 · Amazon Fire T");
        assert_eq!(h3, "HDMI 3 · Amazon Fire T");
        assert_eq!(h1, "HDMI 1");
    }

    #[test]
    fn active_app_detects_roku_home() {
        let legacy_home = ActiveApp {
            id: None,
            name: "Roku".to_string(),
            kind: None,
            app_type: None,
            ui_location: None,
        };
        assert!(legacy_home.is_roku_home());

        let os16_home = ActiveApp {
            id: Some("562859".to_string()),
            name: "Roku Dynamic Menu".to_string(),
            kind: Some(AppKind::Other("home".to_string())),
            app_type: Some("home".to_string()),
            ui_location: Some("home".to_string()),
        };
        assert!(os16_home.is_roku_home());

        let yt = ActiveApp {
            id: Some("837".to_string()),
            name: "YouTube".to_string(),
            kind: Some(AppKind::App),
            app_type: Some("appl".to_string()),
            ui_location: Some("837".to_string()),
        };
        assert!(!yt.is_roku_home());
    }

    #[test]
    fn deep_link_parses_all_five_providers() {
        let yt = parse_deep_link("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s").unwrap();
        assert_eq!(yt.app_id, "837");
        assert_eq!(yt.content_id, "dQw4w9WgXcQ");

        let yt_short = parse_deep_link("https://youtu.be/abc123XYZ").unwrap();
        assert_eq!(yt_short.content_id, "abc123XYZ");

        let nf = parse_deep_link("https://www.netflix.com/watch/80057281?trackId=123").unwrap();
        assert_eq!(nf.app_id, "12");
        assert_eq!(nf.content_id, "80057281");

        let pv = parse_deep_link("https://www.primevideo.com/detail/0G9T4EXAMPLE").unwrap();
        assert_eq!(pv.app_id, "13");
        assert_eq!(pv.content_id, "0G9T4EXAMPLE");

        let dp = parse_deep_link("https://www.disneyplus.com/video/1234-5678-uuid").unwrap();
        assert_eq!(dp.app_id, "291097");
        assert_eq!(dp.content_id, "1234-5678-uuid");

        let sp = parse_deep_link("https://open.spotify.com/intl-es/track/4cOdK2wGLETKBW3PvgPWqT")
            .unwrap();
        assert_eq!(sp.app_id, "22297");
        assert_eq!(sp.content_id, "spotify:track:4cOdK2wGLETKBW3PvgPWqT");
    }

    #[test]
    fn deep_link_rejects_unknown_domains() {
        let err = parse_deep_link("https://example.com/video/123").unwrap_err();
        assert_eq!(err.incident().code, RootCauseCode::UnsupportedDeepLink);
    }
}
