mod editor;
mod form;
mod model;
mod style;
mod view;

use crate::{
    Command, Switch,
    config::{Config, Device},
    discovery::discover,
    webos::Client,
};
use anyhow::Result;
use editor::{ConfigFile, DeviceDraft};
use form::{AutomationForm, DeviceForm, Field};
use gpui::{
    App, AppContext, Application, Bounds, Context, TitlebarOptions, Window, WindowBounds,
    WindowDecorations, WindowOptions, px, rgb, size,
};
use gpui_component::{
    Root,
    theme::{Theme, ThemeMode},
};
use model::{InstalledApp, Work, audio_state, installed_apps};
use serde_json::Value;
use std::{
    cell::RefCell,
    collections::HashMap,
    net::{IpAddr, Ipv4Addr},
    path::PathBuf,
    rc::Rc,
};

const APP_ID: &str = "io.github._0xdbg.LGTVBuddy";

pub fn run(config: PathBuf, state: PathBuf) -> Result<()> {
    let runtime = tokio::runtime::Handle::current();
    let result = Rc::new(RefCell::new(Ok(())));
    let window_result = Rc::clone(&result);
    Application::new().run(move |cx: &mut App| {
        gpui_component::init(cx);
        Theme::change(ThemeMode::Light, None, cx);
        let theme = Theme::global_mut(cx);
        theme.colors.primary = rgb(style::GREEN).into();
        theme.colors.primary_foreground = rgb(0xffffff).into();
        theme.colors.border = rgb(style::BORDER).into();
        theme.colors.background = rgb(style::PAPER).into();
        theme.colors.foreground = rgb(style::INK).into();
        theme.radius = px(9.);
        let bounds = Bounds::centered(None, size(px(1100.), px(750.)), cx);
        let opened = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(890.), px(640.))),
                window_decorations: Some(WindowDecorations::Server),
                app_id: Some(APP_ID.to_owned()),
                titlebar: Some(TitlebarOptions {
                    title: Some("LGTV Buddy".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| {
                let desktop = cx.new(|cx| {
                    let mut desktop = Desktop::new(config, state, runtime);
                    desktop.reload(cx);
                    desktop
                });
                cx.new(|cx| Root::new(desktop, window, cx))
            },
        );
        if let Err(error) = opened {
            *window_result.borrow_mut() = Err(error);
            cx.quit();
        } else {
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            cx.activate(true);
        }
    });
    result.replace(Ok(()))
}

#[derive(Default)]
struct TvState {
    power: Option<String>,
    volume: Option<u8>,
    mute: Option<bool>,
    notice: Option<(String, bool)>,
}

enum Dialog {
    Device(Box<DeviceForm>),
    Settings(AutomationForm),
    Discover,
    Remove(String),
    Apps {
        name: String,
        apps: Option<Vec<InstalledApp>>,
        search: Field,
    },
}

struct Desktop {
    file: ConfigFile,
    state_dir: PathBuf,
    config: Config,
    load_error: Option<String>,
    selected: Option<String>,
    tv: HashMap<String, TvState>,
    current_work: Option<(String, &'static str)>,
    scanning: bool,
    discovered: Option<Result<Vec<Ipv4Addr>>>,
    dialog: Option<Dialog>,
    form_error: Option<String>,
    runtime: tokio::runtime::Handle,
}

impl Desktop {
    fn new(path: PathBuf, state_dir: PathBuf, runtime: tokio::runtime::Handle) -> Self {
        Self {
            file: ConfigFile::new(path),
            state_dir,
            config: Config::default(),
            load_error: None,
            selected: None,
            tv: HashMap::new(),
            current_work: None,
            scanning: false,
            discovered: None,
            dialog: None,
            form_error: None,
            runtime,
        }
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        match self.file.read() {
            Ok(config) => {
                self.config = config;
                self.load_error = None;
                self.tv.clear();
                let next = self
                    .selected_device()
                    .or_else(|| self.config.devices.first())
                    .map(|device| device.name.clone());
                self.selected = None;
                if let Some(name) = next {
                    self.select(name, cx);
                }
            }
            Err(error) => self.load_error = Some(format!("{error:#}")),
        }
    }

    fn selected_device(&self) -> Option<&Device> {
        self.config
            .devices
            .iter()
            .find(|device| Some(&device.name) == self.selected.as_ref())
    }

    fn select(&mut self, name: String, cx: &mut Context<Self>) {
        self.selected = Some(name.clone());
        if let Some(device) = self.selected_device().cloned()
            && !self.tv.contains_key(&name)
            && self.current_work.is_none()
        {
            match Client::is_paired(&device, &self.state_dir) {
                Ok(true) => self.start(device, Work::Refresh, cx),
                Ok(false) => {}
                Err(error) => {
                    self.tv.entry(name).or_default().notice = Some((format!("{error:#}"), true))
                }
            }
        }
        cx.notify();
    }

    fn start_selected(&mut self, work: Work, cx: &mut Context<Self>) {
        if let Some(device) = self.selected_device().cloned() {
            self.start(device, work, cx);
        }
    }

    fn start(&mut self, device: Device, work: Work, cx: &mut Context<Self>) {
        if self.current_work.is_some() {
            return;
        }
        let name = device.name.clone();
        let state = self.state_dir.clone();
        self.tv.entry(name.clone()).or_default().notice = None;
        self.current_work = Some((name.clone(), work.description()));
        let task = self.runtime.spawn(async move {
            let result = work.run(&device, &state).await;
            (work, result)
        });
        cx.spawn(async move |entity, cx| {
            let completed = task.await;
            let _ = entity.update(cx, |desktop, cx| {
                desktop.current_work = None;
                match completed {
                    Ok((work, result)) => desktop.finished(name, work, result, cx),
                    Err(error) => {
                        desktop.tv.entry(name).or_default().notice = Some((error.to_string(), true))
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn finished(
        &mut self,
        name: String,
        work: Work,
        result: Result<Value>,
        cx: &mut Context<Self>,
    ) {
        let tv = self.tv.entry(name.clone()).or_default();
        let value = match result {
            Ok(value) => value,
            Err(error) => {
                if matches!(work, Work::Refresh) {
                    *tv = TvState::default();
                }
                if matches!(&self.dialog, Some(Dialog::Apps { name: target, .. }) if target == &name)
                {
                    self.dialog = None;
                }
                tv.notice = Some((format!("{error:#}"), true));
                return;
            }
        };
        match work {
            Work::Refresh => {
                tv.power = value["power"]["state"].as_str().map(str::to_owned);
                (tv.volume, tv.mute) = audio_state(&value["audio"]);
            }
            Work::Pair => {
                if let Some(device) = self
                    .config
                    .devices
                    .iter()
                    .find(|device| device.name == name)
                    .cloned()
                {
                    self.start(device, Work::Refresh, cx);
                }
            }
            Work::Apps => {
                if let Some(Dialog::Apps {
                    name: target, apps, ..
                }) = &mut self.dialog
                    && target == &name
                {
                    *apps = Some(installed_apps(&value));
                }
            }
            Work::Control(command, note) => {
                tv.notice = Some((value["skipped"].as_str().unwrap_or(note).to_owned(), false));
                match command {
                    Command::PowerOn | Command::ScreenOn => tv.power = Some("Active".into()),
                    Command::PowerOff => {
                        tv.power = Some(value["state"].as_str().unwrap_or("Powered off").into())
                    }
                    Command::ScreenOff => tv.power = Some("Screen Off".into()),
                    Command::Volume { level } => tv.volume = level,
                    Command::Mute { mode } => tv.mute = Some(matches!(mode, Switch::On)),
                    _ => {}
                }
            }
        }
    }

    fn scan(&mut self, cx: &mut Context<Self>) {
        self.dialog = Some(Dialog::Discover);
        cx.notify();
        if self.scanning {
            return;
        }
        self.scanning = true;
        self.discovered = None;
        let task = self.runtime.spawn(discover(3));
        cx.spawn(async move |entity, cx| {
            let result = task
                .await
                .map_err(anyhow::Error::from)
                .and_then(|result| result)
                .map(|devices| {
                    devices
                        .into_iter()
                        .filter_map(|device| match device.address {
                            IpAddr::V4(address) => Some(address),
                            IpAddr::V6(_) => None,
                        })
                        .collect()
                });
            let _ = entity.update(cx, |desktop, cx| {
                desktop.scanning = false;
                desktop.discovered = Some(result);
                cx.notify();
            });
        })
        .detach();
    }

    fn open_editor(&mut self, draft: DeviceDraft, window: &mut Window, cx: &mut Context<Self>) {
        self.form_error = None;
        self.dialog = Some(Dialog::Device(Box::new(DeviceForm::new(draft, window, cx))));
        cx.notify();
    }

    fn add_at(&mut self, address: Option<Ipv4Addr>, window: &mut Window, cx: &mut Context<Self>) {
        let draft = DeviceDraft {
            address: address
                .map(|address| address.to_string())
                .unwrap_or_default(),
            ..Default::default()
        };
        self.open_editor(draft, window, cx);
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let result = self.persist_dialog(cx);
        match result {
            Ok(()) => self.close(cx),
            Err(error) => {
                self.form_error = Some(format!("{error:#}"));
                cx.notify();
            }
        }
    }

    fn persist_dialog(&mut self, cx: &mut Context<Self>) -> Result<()> {
        let mut devices = self.config.devices.clone();
        let mut automation = self.config.automation.clone();
        let mut next = self.selected.clone();
        match self.dialog.as_ref() {
            Some(Dialog::Device(form)) => {
                let device = form.build(cx)?;
                next = Some(device.name.clone());
                if let Some(original) = &form.draft.original {
                    let target = devices
                        .iter_mut()
                        .find(|device| &device.name == original)
                        .ok_or_else(|| {
                            anyhow::anyhow!("The TV was removed. Reload the configuration.")
                        })?;
                    *target = device;
                } else {
                    devices.push(device);
                }
            }
            Some(Dialog::Settings(form)) => automation = form.build(cx)?,
            Some(Dialog::Remove(name)) => {
                devices.retain(|device| &device.name != name);
                next = devices.first().map(|device| device.name.clone());
            }
            _ => return Ok(()),
        }
        let config = Config {
            devices,
            automation,
        };
        self.file.save(&config)?;
        self.config = config;
        self.selected = None;
        self.tv.clear();
        if let Some(name) = next {
            self.select(name, cx);
        }
        Ok(())
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        self.form_error = None;
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
