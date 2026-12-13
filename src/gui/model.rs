use crate::{
    Command, Switch,
    config::Device,
    execute,
    webos::{Client, POWER_STATE},
};
use anyhow::Result;
use serde_json::{Value, json};

pub enum Work {
    Refresh,
    Pair,
    Apps,
    Control(Command),
}

impl Work {
    pub fn description(&self) -> &'static str {
        match self {
            Self::Refresh => "Reading TV status…",
            Self::Pair => "Accept the pairing prompt on your TV.",
            Self::Apps => "Loading installed apps…",
            Self::Control(Command::PowerOn | Command::ScreenOn) => "Waking TV…",
            Self::Control(_) => "Sending command…",
        }
    }

    pub async fn run(&self, device: &Device, state: &std::path::Path) -> Result<Value> {
        match self {
            Self::Pair => Client::pair(device, state).await,
            Self::Apps => execute(device, state, &Command::Apps).await,
            Self::Control(command) => execute(device, state, command).await,
            Self::Refresh => {
                let mut client = Client::open(device, state).await?;
                let power = client.request(POWER_STATE, json!({})).await;
                let audio = if power.is_ok() {
                    client.request("audio/getVolume", json!({})).await.ok()
                } else {
                    None
                };
                client.close().await;
                Ok(json!({"power": power?, "audio": audio}))
            }
        }
    }
}

#[derive(Default)]
pub struct TvState {
    pub paired: bool,
    power: Option<String>,
    pub volume: Option<u8>,
    pub mute: Option<bool>,
    pub error: Option<String>,
    pub notice: Option<String>,
}

impl TvState {
    pub fn reset_after_pairing(&mut self) {
        *self = Self {
            paired: true,
            ..Default::default()
        };
    }

    pub fn sync_pairing(&mut self, pairing: Result<bool>) {
        if self.paired && matches!(pairing, Ok(true)) {
            return;
        }
        *self = Self::default();
        match pairing {
            Ok(paired) => self.paired = paired,
            Err(error) => self.error = Some(format!("{error:#}")),
        }
    }

    pub fn needs_refresh(&self) -> bool {
        self.paired && self.power.is_none() && self.error.is_none()
    }

    pub fn screen_on(&self) -> bool {
        self.power.as_deref() == Some("Active")
    }

    pub fn status(&self) -> &str {
        match self.power.as_deref() {
            Some("Active") => "Screen on",
            Some("Screen Off") => "Screen off",
            Some(state) => state,
            None if self.paired => "Status unavailable",
            None => "Not paired",
        }
    }

    pub fn clear_feedback(&mut self) {
        self.error = None;
        self.notice = None;
    }

    pub fn failed(&mut self, work: &Work, error: anyhow::Error) {
        if matches!(work, Work::Refresh) {
            self.power = None;
            self.volume = None;
            self.mute = None;
        }
        self.error = Some(format!("{error:#}"));
    }

    pub fn refresh(&mut self, value: &Value) {
        self.power = value["power"]["state"].as_str().map(str::to_owned);
        (self.volume, self.mute) = audio_state(&value["audio"]);
    }

    pub fn volume_step(&self, delta: i8) -> Option<u8> {
        let volume = self.volume?;
        let next = (i16::from(volume) + i16::from(delta)).clamp(0, 100) as u8;
        (next != volume).then_some(next)
    }

    pub fn controlled(&mut self, command: Command, value: &Value) {
        let message = match command {
            Command::PowerOn | Command::ScreenOn => {
                self.power = Some("Active".into());
                "Screen turned on"
            }
            Command::PowerOff => {
                self.power = Some(value["state"].as_str().unwrap_or("Powered off").into());
                value["skipped"].as_str().unwrap_or("Power off sent")
            }
            Command::ScreenOff => {
                self.power = Some("Screen Off".into());
                "Screen turned off"
            }
            Command::Volume { level } => {
                self.volume = level;
                "Volume updated"
            }
            Command::Mute { mode } => {
                self.mute = Some(matches!(mode, Switch::On));
                "Audio updated"
            }
            Command::Hdmi { input } => {
                self.notice = Some(format!("Switched to HDMI {input}"));
                return;
            }
            Command::Launch { .. } => "App opened",
            _ => "Command sent",
        };
        self.notice = Some(message.into());
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledApp {
    pub id: String,
    pub title: String,
    search_title: String,
}

pub struct AppCatalog {
    apps: Vec<InstalledApp>,
    query: String,
    matches: Vec<usize>,
}

impl AppCatalog {
    pub fn new(apps: Vec<InstalledApp>) -> Self {
        Self {
            apps,
            query: String::new(),
            matches: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        if self.query.is_empty() {
            self.apps.len()
        } else {
            self.matches.len()
        }
    }

    pub fn get(&self, row: usize) -> Option<(usize, &InstalledApp)> {
        let index = if self.query.is_empty() {
            row
        } else {
            *self.matches.get(row)?
        };
        Some((index, self.apps.get(index)?))
    }

    pub fn set_query(&mut self, raw: &str) -> bool {
        let next = raw.trim().to_lowercase();
        if next == self.query {
            return false;
        }

        // A more specific query can only remove rows from the current results.
        if !self.query.is_empty() && next.contains(&self.query) {
            self.matches
                .retain(|&index| self.apps[index].search_title.contains(&next));
        } else {
            self.matches.clear();
            if !next.is_empty() {
                self.matches.extend(
                    self.apps.iter().enumerate().filter_map(|(index, app)| {
                        app.search_title.contains(&next).then_some(index)
                    }),
                );
            }
        }
        self.query = next;
        true
    }
}

fn audio_state(payload: &Value) -> (Option<u8>, Option<bool>) {
    let volume = payload["volumeStatus"]["volume"]
        .as_u64()
        .or_else(|| payload["volume"].as_u64())
        .filter(|value| *value <= 100)
        .map(|value| value as u8);
    let muted = payload["volumeStatus"]["muteStatus"]
        .as_bool()
        .or_else(|| payload["muted"].as_bool())
        .or_else(|| payload["mute"].as_bool());
    (volume, muted)
}

pub fn installed_apps(payload: &Value) -> Vec<InstalledApp> {
    let mut apps: Vec<_> = payload["launchPoints"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|app| {
            let id = app["id"].as_str().filter(|id| !id.is_empty())?;
            let title = app["title"]
                .as_str()
                .filter(|title| !title.is_empty())
                .unwrap_or(id);
            Some(InstalledApp {
                id: id.to_owned(),
                title: title.to_owned(),
                search_title: title.to_lowercase(),
            })
        })
        .collect();
    apps.sort_by(|left, right| left.search_title.cmp(&right.search_title));
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn naive_filter<'a>(apps: &'a [InstalledApp], raw: &str) -> Vec<(usize, &'a str)> {
        let query = raw.trim().to_lowercase();
        apps.iter()
            .enumerate()
            .filter(|(_, app)| app.title.to_lowercase().contains(&query))
            .map(|(index, app)| (index, app.id.as_str()))
            .collect()
    }

    fn catalog_snapshot(catalog: &AppCatalog) -> Vec<(usize, &str)> {
        (0..catalog.len())
            .map(|row| {
                let (index, app) = catalog.get(row).expect("valid row");
                (index, app.id.as_str())
            })
            .collect()
    }

    #[test]
    fn installed_apps_sorts_case_insensitively_and_handles_missing_titles() {
        let payload = json!({
            "launchPoints": [
                {"id": "", "title": "Ignored"},
                {"title": "Missing ID"},
                {"id": "z-app", "title": "YouTube"},
                {"id": "fallback-id", "title": ""},
                {"id": "a-app", "title": "apple tv"},
                {"id": "u-app", "title": "Über Radio"},
                {"id": "n-app", "title": "Netflix"}
            ]
        });
        let apps = installed_apps(&payload);
        let ids: Vec<_> = apps.iter().map(|app| app.id.as_str()).collect();
        let titles: Vec<_> = apps.iter().map(|app| app.title.as_str()).collect();
        assert_eq!(ids, vec!["a-app", "fallback-id", "n-app", "z-app", "u-app"]);
        assert_eq!(
            titles,
            vec![
                "apple tv",
                "fallback-id",
                "Netflix",
                "YouTube",
                "Über Radio"
            ]
        );
    }

    #[test]
    fn app_catalog_matches_naive_filter_across_incremental_and_unicode_queries() {
        let payload = json!({
            "launchPoints": [
                {"id": "nf", "title": "Netflix"},
                {"id": "nf-kids", "title": "Netflix Kids"},
                {"id": "yt", "title": "YouTube TV"},
                {"id": "uber", "title": "Über Radio"},
                {"id": "canal", "title": "Canal+ Cinéma"},
                {"id": "greek", "title": "ΣΟΦΙΑ TV"}
            ]
        });
        let apps = installed_apps(&payload);
        let mut catalog = AppCatalog::new(apps.clone());

        assert_eq!(catalog_snapshot(&catalog), naive_filter(&apps, ""));
        assert!(catalog.get(catalog.len()).is_none());

        // Same effective empty query (whitespace) reports no change.
        assert!(!catalog.set_query("   "));
        assert_eq!(catalog_snapshot(&catalog), naive_filter(&apps, "   "));

        let sequence = [
            ("N", true),
            ("n ", false),
            ("Ne", true),
            ("Net", true),
            ("Netf", true),
            ("Netflix", true),
            ("NETFLIX", false),
            ("Netflix ", false),
            ("Netflixx", true),
            ("Netflixxx", true),
            ("Net", true),
            ("flix", true),
            ("tflix", true),
            ("netflix", true),
            ("   ", true),
            ("über", true),
            ("ÜBER", false),
            ("cinéma", true),
            ("σοφια", true),
            ("TV", true),
            ("zzz", true),
            ("", true),
        ];

        for (query, expected_changed) in sequence {
            assert_eq!(
                catalog.set_query(query),
                expected_changed,
                "change flag mismatch for query {query:?}"
            );
            assert_eq!(
                catalog_snapshot(&catalog),
                naive_filter(&apps, query),
                "result mismatch for query {query:?}"
            );
            assert!(catalog.get(catalog.len()).is_none());
        }
    }

    #[test]
    fn empty_app_catalog_handles_queries_safely() {
        let mut catalog = AppCatalog::new(Vec::new());
        assert_eq!(catalog.len(), 0);
        assert!(catalog.get(0).is_none());
        assert!(catalog.set_query("tv"));
        assert_eq!(catalog.len(), 0);
        assert!(catalog.get(0).is_none());
        assert!(catalog.set_query(""));
        assert_eq!(catalog.len(), 0);
    }
}
