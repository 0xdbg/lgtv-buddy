use crate::{
    config::{Automation, Device},
    webos::{Client, FOREGROUND, SCREEN_OFF},
};
use anyhow::{Context, Result, ensure};
use futures_util::{StreamExt, future::join_all};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};
use tokio::{
    task::JoinSet,
    time::{Instant, MissedTickBehavior, interval, timeout},
};
use zbus::{
    Connection,
    zvariant::{OwnedFd, OwnedObjectPath},
};

type SessionEntry = (String, u32, String, String, OwnedObjectPath);

#[zbus::proxy(
    interface = "org.freedesktop.login1.Manager",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1"
)]
trait LoginManager {
    fn inhibit(&self, what: &str, who: &str, why: &str, mode: &str) -> zbus::Result<OwnedFd>;
    fn list_sessions(&self) -> zbus::Result<Vec<SessionEntry>>;

    #[zbus(signal)]
    fn prepare_for_sleep(&self, preparing: bool) -> zbus::Result<()>;

    #[zbus(signal)]
    fn prepare_for_shutdown(&self, preparing: bool) -> zbus::Result<()>;
}

#[zbus::proxy(
    interface = "org.freedesktop.login1.Session",
    default_service = "org.freedesktop.login1"
)]
trait LoginSession {
    #[zbus(property(emits_changed_signal = "false"))]
    fn active(&self) -> zbus::Result<bool>;
    #[zbus(property(emits_changed_signal = "false"))]
    fn remote(&self) -> zbus::Result<bool>;
    #[zbus(property(emits_changed_signal = "false"), name = "Type")]
    fn session_type(&self) -> zbus::Result<String>;
    #[zbus(property(emits_changed_signal = "false"))]
    fn idle_hint(&self) -> zbus::Result<bool>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Wake,
    Off,
    Blank,
    Unblank,
}

pub async fn apply(device: &Device, state: &Path, action: Action) -> Result<Value> {
    if !device.manage {
        return Ok(json!({"skipped": "automatic management disabled"}));
    }
    if action == Action::Wake {
        if device.connector_active()? {
            return Client::wake(device, state, true).await;
        }
        return Ok(json!({"skipped": "DRM connector inactive"}));
    }

    let mut client = Client::open(device, state).await?;
    let result = apply_paired(&mut client, device, action).await;
    client.close().await;
    result
}

async fn apply_paired(client: &mut Client<'_>, device: &Device, action: Action) -> Result<Value> {
    if device.only_when_on_hdmi {
        let hdmi = device.hdmi.context("HDMI input missing")?;
        let expected = format!("com.webos.app.hdmi{hdmi}");
        let foreground = client.request(FOREGROUND, json!({})).await?;
        if foreground["appId"] != expected {
            return Ok(json!({"skipped": "TV is using another app or input"}));
        }
    }

    match action {
        Action::Blank => client.request(SCREEN_OFF, json!({})).await,
        Action::Unblank => client.screen_on().await,
        Action::Off => client.power_off().await,
        Action::Wake => unreachable!("wake already handled"),
    }
}

struct Managed<'a> {
    device: &'a Device,
    connected: Option<bool>,
    blanked: bool,
    attempted_blank: bool,
    job_pending: bool,
}

impl<'a> Managed<'a> {
    fn new(device: &'a Device) -> Self {
        Self {
            device,
            connected: device.connector_active().ok(),
            blanked: false,
            attempted_blank: false,
            job_pending: false,
        }
    }
}

type Jobs = JoinSet<(usize, Action, bool)>;
const POWER_DOWN_BUDGET: Duration = Duration::from_secs(3);

pub async fn run(options: &Automation, devices: &[&Device], state: &Path) -> Result<()> {
    let mut devices: Vec<_> = devices
        .iter()
        .copied()
        .filter(|device| device.manage)
        .map(Managed::new)
        .collect();
    ensure!(
        !devices.is_empty(),
        "enable manage on at least one selected TV"
    );

    let bus = Connection::system()
        .await
        .context("connecting to the system D-Bus")?;
    let manager = LoginManagerProxy::new(&bus).await?;
    let mut sleep = manager.receive_prepare_for_sleep().await?;
    let mut shutdown = manager.receive_prepare_for_shutdown().await?;
    let mut inhibitor = Some(inhibit(&manager).await?);
    let mut jobs = Jobs::new();
    if options.wake_on_start {
        start_wake(&mut devices, &mut jobs, state);
    }

    let mut sleeping = false;
    let mut shutting_down = false;
    let mut idle_since = None;
    let mut tick = interval(Duration::from_secs(2));
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            biased;
            message = shutdown.next() => {
                let preparing = *message.context("logind shutdown stream closed")?.args()?.preparing();
                if preparing && !shutting_down {
                    shutting_down = true;
                    if !sleeping {
                        power_down(&mut devices, &mut jobs, state).await;
                    }
                    inhibitor.take();
                } else if !preparing && shutting_down {
                    shutting_down = false;
                    if !sleeping {
                        inhibitor = Some(inhibit(&manager).await?);
                        start_wake(&mut devices, &mut jobs, state);
                    }
                }
            }
            message = sleep.next() => {
                let preparing = *message.context("logind sleep stream closed")?.args()?.preparing();
                if preparing && !sleeping {
                    sleeping = true;
                    idle_since = None;
                    if !shutting_down {
                        power_down(&mut devices, &mut jobs, state).await;
                    }
                    inhibitor.take();
                } else if !preparing && sleeping {
                    sleeping = false;
                    if !shutting_down {
                        inhibitor = Some(inhibit(&manager).await?);
                        start_wake(&mut devices, &mut jobs, state);
                    }
                }
            }
            Some(result) = jobs.join_next(), if !jobs.is_empty() => {
                let (index, action, applied) = result.context("automation task failed")?;
                let entry = &mut devices[index];
                entry.job_pending = false;
                if applied {
                    entry.blanked = action == Action::Blank;
                }
            }
            _ = tick.tick(), if !sleeping && !shutting_down => {
                let idle = if let Some(seconds) = options.idle_seconds {
                    match timeout(Duration::from_millis(750), session_idle(&bus, &manager)).await {
                        Ok(Ok(true)) => {
                            let since = idle_since.get_or_insert_with(Instant::now);
                            Some(since.elapsed() >= Duration::from_secs(seconds))
                        }
                        Ok(Ok(false)) => {
                            idle_since = None;
                            Some(false)
                        }
                        _ => {
                            idle_since = None;
                            None
                        }
                    }
                } else {
                    Some(false)
                };
                for (index, entry) in devices.iter_mut().enumerate() {
                    if entry.job_pending {
                        continue;
                    }
                    let action = poll_action(entry, idle);
                    if let Some(action) = action {
                        submit(&mut jobs, index, entry, state, action);
                    }
                }
            }
        }
        debug_assert_eq!(inhibitor.is_some(), !sleeping && !shutting_down);
    }
}

fn poll_action(entry: &mut Managed<'_>, idle: Option<bool>) -> Option<Action> {
    let connected = entry.device.connector_active().ok()?;
    let previous = entry.connected.replace(connected);
    if previous.is_some_and(|previous| previous != connected) {
        entry.attempted_blank = false;
        return Some(if connected { Action::Wake } else { Action::Off });
    }
    if !connected {
        return None;
    }
    match idle {
        Some(true) if !entry.blanked && !entry.attempted_blank => {
            entry.attempted_blank = true;
            Some(Action::Blank)
        }
        Some(false) => {
            entry.attempted_blank = false;
            if entry.blanked {
                Some(Action::Unblank)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn submit(jobs: &mut Jobs, index: usize, entry: &mut Managed<'_>, state: &Path, action: Action) {
    entry.job_pending = true;
    let device = entry.device.clone();
    let state = state.to_owned();
    jobs.spawn(async move { (index, action, report(&device, &state, action).await) });
}

async fn inhibit(manager: &LoginManagerProxy<'_>) -> Result<OwnedFd> {
    manager
        .inhibit(
            "sleep:shutdown",
            "lgtv-buddy",
            "Turn off managed LG displays",
            "delay",
        )
        .await
        .context("acquiring logind sleep/shutdown delay inhibitor")
}

async fn session_idle(bus: &Connection, manager: &LoginManagerProxy<'_>) -> Result<bool> {
    let sessions = manager.list_sessions().await?;
    let states = join_all(
        sessions
            .into_iter()
            .filter(|entry| !entry.3.is_empty())
            .map(|entry| async move {
                let session = LoginSessionProxy::builder(bus)
                    .path(entry.4)?
                    .build()
                    .await?;
                if !session.active().await?
                    || session.remote().await?
                    || !matches!(session.session_type().await?.as_str(), "wayland" | "x11")
                {
                    return Ok::<_, zbus::Error>(None);
                }
                Ok(Some(session.idle_hint().await?))
            }),
    )
    .await;
    let states = states.into_iter().collect::<zbus::Result<Vec<_>>>()?;
    let mut idle = states.into_iter().flatten().peekable();
    Ok(idle.peek().is_some() && idle.all(|idle| idle))
}

async fn report(device: &Device, state: &Path, action: Action) -> bool {
    match apply(device, state, action).await {
        Ok(value) => {
            eprintln!("{}: {action:?} {value}", device.name);
            value.get("skipped").is_none()
        }
        Err(error) => {
            eprintln!("{}: {action:?} failed: {error:#}", device.name);
            false
        }
    }
}

fn start_wake(devices: &mut [Managed<'_>], jobs: &mut Jobs, state: &Path) {
    for (index, entry) in devices.iter_mut().enumerate() {
        entry.connected = entry.device.connector_active().ok();
        entry.blanked = false;
        entry.attempted_blank = false;
        submit(jobs, index, entry, state, Action::Wake);
    }
}

async fn power_down(devices: &mut [Managed<'_>], jobs: &mut Jobs, state: &Path) {
    jobs.shutdown().await;
    for entry in devices.iter_mut() {
        entry.job_pending = false;
        entry.blanked = false;
        entry.attempted_blank = false;
    }
    if timeout(
        POWER_DOWN_BUDGET,
        join_all(
            devices
                .iter()
                .filter(|entry| entry.connected != Some(false))
                .map(|entry| report(entry.device, state, Action::Off)),
        ),
    )
    .await
    .is_err()
    {
        eprintln!("power-off work exceeded the logind delay budget");
    }
}
