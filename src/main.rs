mod automation;
mod config;
mod discovery;
#[cfg(feature = "gui")]
mod gui;
mod webos;

use anyhow::{Context, Result, bail};
use automation::{Action, apply};
use clap::{Parser, Subcommand, ValueEnum};
use config::{Config, Device, default_dir};
use futures_util::future::join_all;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};
use webos::{Client, FOREGROUND, LAUNCH, POWER_STATE, SCREEN_OFF};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Configuration file (default: $XDG_CONFIG_HOME/lgtv-buddy/config.json)
    #[arg(long, global = true, env = "LGTV_BUDDY_CONFIG")]
    config: Option<PathBuf>,

    /// Directory for pairing keys and TLS fingerprints (default: $XDG_STATE_HOME/lgtv-buddy)
    #[arg(long, global = true, env = "LGTV_BUDDY_STATE_DIR")]
    state_dir: Option<PathBuf>,

    /// Select a named TV. Repeat to target several. Defaults to all configured TVs.
    #[arg(short, long, global = true)]
    device: Vec<String>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Open the desktop control panel
    #[cfg(feature = "gui")]
    Gui,
    /// Find TVs advertising their webOS service on the local network
    Discover {
        #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u64).range(1..=30))]
        seconds: u64,
    },
    /// List configured TVs
    List,
    /// Pair an awake TV. Accept the prompt with its remote.
    Pair,
    /// Wake the TV and select its configured HDMI input
    PowerOn,
    /// Send only a Wake-on-LAN packet
    Wake,
    /// Power off the TV
    PowerOff,
    /// Turn off the panel while leaving the TV running
    ScreenOff,
    /// Restore the panel and wake the TV if necessary
    ScreenOn,
    /// Read the TV's power state
    Status,
    /// Report the foreground app
    Foreground,
    /// Select an HDMI input
    Hdmi {
        #[arg(value_parser = clap::value_parser!(u8).range(1..=4))]
        input: u8,
    },
    /// Read or change the TV volume
    Volume {
        #[arg(value_parser = clap::value_parser!(u8).range(0..=100))]
        level: Option<u8>,
    },
    /// Mute or unmute audio
    Mute { mode: Switch },
    /// List launchable apps
    Apps,
    /// Launch a webOS app
    Launch { id: String },
    /// Close a webOS app
    Close { id: String },
    /// Send a remote key such as HOME, UP, or ENTER
    Button { key: String },
    /// Read webOS system and model information
    Info,
    /// Send a webOS SSAP request with an optional JSON object
    Request {
        uri: String,
        #[arg(default_value = "{}", value_parser = json_object)]
        payload: Value,
    },
    /// Run one automation action from an external idle or power hook
    Event { event: Event },
    /// Monitor systemd-logind sleep, shutdown, idle and DRM connector changes
    Daemon,
}

#[derive(Clone, ValueEnum)]
enum Switch {
    On,
    Off,
}

#[derive(Clone, ValueEnum)]
enum Event {
    Sleep,
    Resume,
    Shutdown,
    Idle,
    Active,
}

fn json_object(input: &str) -> Result<Value> {
    let value: Value = serde_json::from_str(input)?;
    if value.is_object() {
        Ok(value)
    } else {
        bail!("payload must be a JSON object")
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    match run(Cli::parse()).await {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("lgtv-buddy: {error:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli) -> Result<bool> {
    if let Command::Discover { seconds } = cli.command {
        println!(
            "{}",
            serde_json::to_string_pretty(&discovery::discover(seconds).await?)?
        );
        return Ok(true);
    }
    let path = match cli.config {
        Some(path) => path,
        None => default_dir("XDG_CONFIG_HOME", ".config")?.join("config.json"),
    };
    #[cfg(feature = "gui")]
    if let Command::Gui = cli.command {
        if !cli.device.is_empty() {
            bail!("select the TV from the desktop app");
        }
        let state = state_path(cli.state_dir)?;
        gui::run(path, state)?;
        return Ok(true);
    }
    let config = Config::read(&path)?;
    let devices = config.select(&cli.device)?;
    if let Command::List = cli.command {
        let result: Vec<_> = devices
            .iter()
            .map(|device| {
                json!({"name": device.name, "address": device.address, "port": device.port(),
                "manage": device.manage, "hdmi": device.hdmi, "connector": device.connector})
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&result)?);
        return Ok(true);
    }

    let state = state_path(cli.state_dir)?;
    match cli.command {
        Command::Daemon => {
            automation::run(&config.automation, &devices, &state)
                .await
                .context("running the automation daemon")?;
            Ok(true)
        }
        Command::Pair => {
            // Pair in order so the user knows which on-screen prompt to confirm.
            let mut results = Vec::new();
            for device in devices {
                eprintln!(
                    "{} ({}): accept the pairing prompt on the TV",
                    device.name, device.address
                );
                results.push((device, Client::pair(device, &state).await));
            }
            print_results(results)
        }
        command => print_results(
            join_all(devices.into_iter().map(|device| {
                let state = &state;
                let command = &command;
                async move { (device, execute(device, state, command).await) }
            }))
            .await,
        ),
    }
}

fn state_path(path: Option<PathBuf>) -> Result<PathBuf> {
    path.map_or_else(|| default_dir("XDG_STATE_HOME", ".local/state"), Ok)
}

fn print_results(results: Vec<(&Device, Result<Value>)>) -> Result<bool> {
    let mut ok = true;
    let mut output = serde_json::Map::new();
    for (device, result) in results {
        let entry = match result {
            Ok(value) => json!({"ok": true, "result": value}),
            Err(error) => {
                ok = false;
                json!({"ok": false, "error": format!("{error:#}")})
            }
        };
        output.insert(device.name.clone(), entry);
    }
    println!("{}", serde_json::to_string_pretty(&output)?);
    Ok(ok)
}

async fn execute(device: &Device, state: &Path, command: &Command) -> Result<Value> {
    match command {
        Command::Wake => return webos::send_wol(device).await,
        Command::PowerOn => return Client::wake(device, state, true).await,
        Command::ScreenOn => return Client::wake(device, state, false).await,
        Command::Event { event } => {
            return apply(
                device,
                state,
                match event {
                    Event::Sleep | Event::Shutdown => Action::Off,
                    Event::Resume => Action::Wake,
                    Event::Idle => Action::Blank,
                    Event::Active => Action::Unblank,
                },
            )
            .await;
        }
        _ => {}
    }
    let mut client = Client::open(device, state).await?;
    let result = execute_paired(&mut client, command).await;
    client.close().await;
    result
}

async fn execute_paired(client: &mut Client<'_>, command: &Command) -> Result<Value> {
    let (uri, payload) = match command {
        Command::PowerOff => return client.power_off().await,
        Command::ScreenOff => (SCREEN_OFF, json!({})),
        Command::Status => (POWER_STATE, json!({})),
        Command::Foreground => (FOREGROUND, json!({})),
        Command::Hdmi { input } => return client.set_hdmi(*input).await,
        Command::Volume { level: Some(level) } => ("audio/setVolume", json!({"volume": level})),
        Command::Volume { level: None } => ("audio/getVolume", json!({})),
        Command::Mute { mode } => ("audio/setMute", json!({"mute": matches!(mode, Switch::On)})),
        Command::Apps => ("com.webos.applicationManager/listLaunchPoints", json!({})),
        Command::Launch { id } => (LAUNCH, json!({"id": id})),
        Command::Close { id } => ("system.launcher/close", json!({"id": id})),
        Command::Button { key } => return client.button(key).await,
        Command::Info => ("system/getSystemInfo", json!({})),
        Command::Request { uri, payload } => (uri.as_str(), payload.clone()),
        _ => unreachable!("command already handled"),
    };
    client.request(uri, payload).await
}
