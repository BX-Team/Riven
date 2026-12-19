use serde::Deserialize;

use crate::{PlayError, base_url, network, read};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    Warning,
    #[default]
    #[serde(other)]
    Info,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Text {
    pub en: String,
    pub ru: Option<String>,
}

/// What BX Team tells everyone who runs the launcher.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub text: Option<Text>,
    #[serde(default)]
    pub tone: Tone,
    pub url: Option<String>,
    /// The oldest Riven that BX Team still supports.
    pub min_version: Option<String>,
}

impl Notice {
    /// The announcement in the language of `locale`, English when it has no translation.
    pub fn message(&self, locale: &str) -> Option<&str> {
        let text = self.text.as_ref()?;
        let translated = text.ru.as_deref().filter(|_| locale.starts_with("ru"));
        Some(translated.unwrap_or(&text.en))
    }

    /// The page with the details; anything but https is ignored.
    pub fn link(&self) -> Option<&str> {
        self.url.as_deref().filter(|u| u.starts_with("https://"))
    }
}

#[derive(Deserialize)]
struct Answer {
    launcher: Option<Notice>,
}

/// The notice shown now, if any; needs no BX ID session.
pub async fn fetch() -> Result<Option<Notice>, PlayError> {
    let response = riven_sources::client()
        .get(format!("{}/v1/auth/notice", base_url()))
        .send()
        .await
        .map_err(network)?;
    Ok(read::<Answer>(response).await?.launcher)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_answers_older_and_newer_than_this_launcher() {
        let old: Answer = serde_json::from_str(r#"{"banner":null}"#).unwrap();
        assert!(old.launcher.is_none());
        let new: Answer = serde_json::from_str(
            r#"{"launcher":{"text":{"en":"Down","de":"Weg"},"tone":"party","minVersion":"1.4.0"}}"#,
        )
        .unwrap();
        let notice = new.launcher.unwrap();
        assert_eq!(notice.tone, Tone::Info);
        assert_eq!(notice.message("ru-RU"), Some("Down"));
        assert_eq!(notice.min_version.as_deref(), Some("1.4.0"));
    }
}
