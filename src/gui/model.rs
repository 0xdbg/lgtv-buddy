use crate::{
    Command,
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
    Control(Command, &'static str),
}

impl Work {
    pub fn description(&self) -> &'static str {
        match self {
            Self::Refresh => "Reading TV status…",
            Self::Pair => "Accept the pairing prompt on your TV.",
            Self::Apps => "Loading installed apps…",
            Self::Control(Command::PowerOn | Command::ScreenOn, _) => "Waking TV…",
            Self::Control(_, _) => "Sending command…",
        }
    }

    pub async fn run(&self, device: &Device, state: &std::path::Path) -> Result<Value> {
        match self {
            Self::Pair => Client::pair(device, state).await,
            Self::Apps => execute(device, state, &Command::Apps).await,
            Self::Control(command, _) => execute(device, state, command).await,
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

pub struct InstalledApp {
    pub id: String,
    pub title: String,
}

pub fn audio_state(payload: &Value) -> (Option<u8>, Option<bool>) {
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
                id: id.into(),
                title: title.into(),
            })
        })
        .collect();
    apps.sort_by_cached_key(|app| app.title.to_lowercase());
    apps
}
