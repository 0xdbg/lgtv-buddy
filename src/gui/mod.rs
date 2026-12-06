mod editor;
mod style;

use crate::{
    Command, Switch,
    config::{Config, Device},
    discovery::discover,
    execute,
    webos::{Client, POWER_STATE},
};
use anyhow::Result;
use editor::{AutomationDraft, ConfigFile, DeviceDraft, DialogAction};
use eframe::egui::{self, Align, Layout, RichText, Ui, vec2};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr},
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
};
use style::{
    AMBER, BG, BORDER, CONTROL, DANGER, MINT, MUTED, SIDEBAR, SURFACE, badge, heading, label,
    panel, primary, secondary,
};

const APP_ID: &str = "io.github._0xdbg.LGTVBuddy";

pub fn run(config: PathBuf, state: PathBuf) -> Result<()> {
    let runtime = tokio::runtime::Handle::current();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("LGTV Buddy")
            .with_inner_size([1130.0, 770.0])
            .with_min_inner_size([910.0, 650.0]),
        ..Default::default()
    };
    eframe::run_native(
        APP_ID,
        options,
        Box::new(move |creation| {
            style::install(&creation.egui_ctx);
            Ok(Box::new(Desktop::new(
                config,
                state,
                runtime,
                &creation.egui_ctx,
            )))
        }),
    )
    .map_err(|error| anyhow::anyhow!("Opening the desktop window: {error}"))
}

enum Work {
    Refresh,
    Pair,
    Apps,
    Control(Command, &'static str),
}

impl Work {
    fn description(&self) -> &'static str {
        match self {
            Self::Refresh => "Reading TV status…",
            Self::Pair => "Accept the pairing prompt on your TV.",
            Self::Apps => "Loading installed apps…",
            Self::Control(Command::PowerOn | Command::ScreenOn, _) => "Waking TV…",
            Self::Control(_, _) => "Sending command…",
        }
    }

    async fn run(&self, device: &Device, state: &std::path::Path) -> Result<Value> {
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

enum Incoming {
    Work {
        name: String,
        work: Work,
        result: Result<Value>,
    },
    Scan(Result<Vec<Ipv4Addr>>),
}

#[derive(Default)]
struct TvState {
    power: Option<String>,
    volume: Option<u8>,
    mute: Option<bool>,
    volume_draft: Option<u8>,
    notice: Option<(String, bool)>,
}

struct InstalledApp {
    id: String,
    title: String,
}

enum Dialog {
    Device(DeviceDraft),
    Automation(AutomationDraft),
    Discover,
    Remove(String),
    Apps {
        name: String,
        apps: Vec<InstalledApp>,
        query: String,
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
    sender: Sender<Incoming>,
    receiver: Receiver<Incoming>,
    runtime: tokio::runtime::Handle,
}

impl Desktop {
    fn new(
        path: PathBuf,
        state_dir: PathBuf,
        runtime: tokio::runtime::Handle,
        ctx: &egui::Context,
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        let mut app = Self {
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
            sender,
            receiver,
            runtime,
        };
        app.reload(ctx);
        app
    }

    fn reload(&mut self, ctx: &egui::Context) {
        match self.file.read() {
            Ok(config) => {
                self.config = config;
                self.load_error = None;
                self.tv.clear();
                let next = self
                    .selected
                    .as_ref()
                    .and_then(|current| {
                        self.config
                            .devices
                            .iter()
                            .find(|device| &device.name == current)
                    })
                    .or_else(|| self.config.devices.first())
                    .map(|device| device.name.clone());
                self.selected = None;
                if let Some(name) = next {
                    self.select(&name, ctx);
                }
            }
            Err(error) => self.load_error = Some(format!("{error:#}")),
        }
    }

    fn is_paired(&self, device: &Device) -> bool {
        Client::is_paired(device, &self.state_dir).unwrap_or_default()
    }

    fn select(&mut self, name: &str, ctx: &egui::Context) {
        self.selected = Some(name.to_owned());
        if let Some(device) = self
            .config
            .devices
            .iter()
            .find(|device| device.name == name)
            && !self.tv.contains_key(name)
            && self.current_work.is_none()
        {
            match Client::is_paired(device, &self.state_dir) {
                Ok(true) => self.start(device.clone(), Work::Refresh, ctx),
                Ok(false) => {}
                Err(error) => {
                    self.tv.entry(name.to_owned()).or_default().notice =
                        Some((format!("{error:#}"), true));
                }
            }
        }
    }

    fn start(&mut self, device: Device, work: Work, ctx: &egui::Context) {
        if self.current_work.is_some() {
            return;
        }
        let name = device.name.clone();
        let tv = self.tv.entry(name.clone()).or_default();
        tv.notice = None;
        self.current_work = Some((name.clone(), work.description()));
        let sender = self.sender.clone();
        let state = self.state_dir.clone();
        let ctx = ctx.clone();
        self.runtime.spawn(async move {
            let result = work.run(&device, &state).await;
            let _ = sender.send(Incoming::Work { name, work, result });
            ctx.request_repaint();
        });
    }

    fn scan(&mut self, ctx: &egui::Context) {
        self.dialog = Some(Dialog::Discover);
        if self.scanning {
            return;
        }
        self.scanning = true;
        self.discovered = None;
        let sender = self.sender.clone();
        let ctx = ctx.clone();
        self.runtime.spawn(async move {
            let found = discover(3).await.map(|devices| {
                devices
                    .into_iter()
                    .filter_map(|device| match device.address {
                        IpAddr::V4(address) => Some(address),
                        IpAddr::V6(_) => None,
                    })
                    .collect()
            });
            let _ = sender.send(Incoming::Scan(found));
            ctx.request_repaint();
        });
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(message) = self.receiver.try_recv() {
            match message {
                Incoming::Work { name, work, result } => {
                    self.current_work = None;
                    self.finished(name, work, result, ctx);
                }
                Incoming::Scan(result) => {
                    self.scanning = false;
                    self.discovered = Some(result);
                }
            }
        }
    }

    fn finished(&mut self, name: String, work: Work, result: Result<Value>, ctx: &egui::Context) {
        let tv = self.tv.entry(name.clone()).or_default();
        let value = match result {
            Ok(value) => value,
            Err(error) => {
                if matches!(work, Work::Refresh) {
                    tv.power = None;
                    tv.volume = None;
                    tv.mute = None;
                }
                tv.volume_draft = None;
                tv.notice = Some((format!("{error:#}"), true));
                return;
            }
        };
        match work {
            Work::Refresh => {
                tv.power = value["power"]["state"].as_str().map(str::to_owned);
                (tv.volume, tv.mute) = audio_state(&value["audio"]);
                tv.volume_draft = None;
                if tv.power.is_none() {
                    tv.notice = Some(("The TV did not report a power state.".to_owned(), true));
                }
            }
            Work::Pair => {
                tv.notice = Some(("TV paired successfully.".to_owned(), false));
                if let Some(device) = self
                    .config
                    .devices
                    .iter()
                    .find(|device| device.name == name)
                    .cloned()
                {
                    self.start(device, Work::Refresh, ctx);
                }
            }
            Work::Apps => {
                if self.selected.as_deref() == Some(&name) && self.dialog.is_none() {
                    self.dialog = Some(Dialog::Apps {
                        name,
                        apps: installed_apps(&value),
                        query: String::new(),
                    });
                }
            }
            Work::Control(command, note) => {
                let note = value["skipped"].as_str().unwrap_or(note);
                tv.notice = Some((note.to_owned(), false));
                match command {
                    Command::PowerOn | Command::ScreenOn => tv.power = Some("Active".into()),
                    Command::PowerOff => {
                        tv.power = Some(value["state"].as_str().unwrap_or("Powered off").into())
                    }
                    Command::ScreenOff => tv.power = Some("Screen Off".into()),
                    Command::Volume { level } => {
                        tv.volume = level;
                        tv.volume_draft = None;
                    }
                    Command::Mute { mode } => tv.mute = Some(matches!(mode, Switch::On)),
                    _ => {}
                }
            }
        }
    }

    fn header(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("header")
            .frame(
                egui::Frame::new()
                    .fill(SIDEBAR)
                    .inner_margin(egui::Margin::symmetric(19, 13))
                    .stroke(egui::Stroke::new(1.0_f32, BORDER)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    style::icon(ui, 38.0, MINT, BG);
                    ui.label(RichText::new("LGTV Buddy").size(23.0).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary(ui, "Settings", 91.0).clicked() {
                            self.form_error = None;
                            self.dialog =
                                Some(Dialog::Automation((&self.config.automation).into()));
                        }
                        if ui
                            .add_enabled(
                                self.load_error.is_none(),
                                egui::Button::new("Discover TVs").min_size(vec2(112.0, 38.0)),
                            )
                            .clicked()
                        {
                            self.scan(ctx);
                        }
                    });
                });
            });
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("devices")
            .exact_width(228.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(SIDEBAR)
                    .inner_margin(egui::Margin::same(16))
                    .stroke(egui::Stroke::new(1.0_f32, BORDER)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    heading(ui, "Your TVs");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                self.load_error.is_none() && self.current_work.is_none(),
                                egui::Button::new("Add TV").min_size(vec2(68.0, 34.0)),
                            )
                            .clicked()
                        {
                            self.form_error = None;
                            self.dialog = Some(Dialog::Device(DeviceDraft::default()));
                        }
                    });
                });
                ui.add_space(8.0);
                if self.config.devices.is_empty() {
                    label(ui, "No TVs added yet.");
                }
                let mut selected = None;
                egui::ScrollArea::vertical()
                    .id_salt("device list")
                    .show(ui, |ui| {
                        for device in &self.config.devices {
                            let active = self.selected.as_deref() == Some(&device.name);
                            let fill = if active {
                                egui::Color32::from_rgb(28, 54, 60)
                            } else {
                                SURFACE
                            };
                            let name = if device.name.chars().count() > 19 {
                                format!("{}…", device.name.chars().take(17).collect::<String>())
                            } else {
                                device.name.clone()
                            };
                            let text = format!("{name}\n{}", device.address);
                            let response = ui.add_sized(
                                [ui.available_width(), 57.0],
                                egui::Button::new(text).fill(fill).stroke(egui::Stroke::new(
                                    1.0_f32,
                                    if active { MINT } else { BORDER },
                                )),
                            );
                            if response.on_hover_text(&device.name).clicked() {
                                selected = Some(device.name.clone());
                            }
                        }
                    });
                if let Some(name) = selected {
                    self.select(&name, ctx);
                }
            });
    }

    fn content(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG)
                    .inner_margin(egui::Margin::symmetric(22, 18)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if let Some(error) = self.load_error.clone() {
                            panel(SURFACE, 20).show(ui, |ui| {
                                heading(ui, "Configuration unavailable");
                                ui.label(RichText::new(error).color(DANGER));
                                if secondary(ui, "Reload configuration", 155.0).clicked() {
                                    self.reload(ctx);
                                }
                            });
                        } else if let Some(device) = self
                            .config
                            .devices
                            .iter()
                            .find(|device| self.selected.as_ref() == Some(&device.name))
                            .cloned()
                        {
                            self.controls(ui, &device, ctx);
                        } else {
                            self.empty(ui, ctx);
                        }
                    });
            });
    }

    fn empty(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.add_space(25.0);
        panel(SURFACE, 28).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            style::icon(ui, 52.0, CONTROL, MINT);
            ui.add_space(7.0);
            ui.label(RichText::new("Add your first LG TV").size(31.0).strong());
            label(
                ui,
                "Turn on the TV and connect it to the same network as this computer.",
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if primary(ui, "Discover TVs", 131.0).clicked() {
                    self.scan(ctx);
                }
                if secondary(ui, "Add by IP", 111.0).clicked() {
                    self.form_error = None;
                    self.dialog = Some(Dialog::Device(DeviceDraft::default()));
                }
            });
        });
    }

    fn controls(&mut self, ui: &mut Ui, device: &Device, ctx: &egui::Context) {
        let paired = self.is_paired(device);
        let busy = self.current_work.is_some();
        let tv = self.tv.entry(device.name.clone()).or_default();
        let (mut work, mut dialog) = (None, None);
        ui.horizontal(|ui| {
            ui.label(RichText::new("TV controls").size(28.0).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if secondary(ui, "Edit TV", 81.0).clicked() {
                        dialog = Some(Dialog::Device(device.into()));
                    }
                    if ui
                        .add_enabled(
                            paired,
                            egui::Button::new("Refresh").min_size(vec2(86.0, 38.0)),
                        )
                        .clicked()
                    {
                        work = Some(Work::Refresh);
                    }
                });
            });
        });
        let (status, accent) = power_label(paired, tv.power.as_deref());
        style::display(
            ui,
            &device.name,
            &device.address.to_string(),
            status,
            accent,
        );
        ui.horizontal(|ui| {
            if paired {
                badge(ui, "Paired", MINT);
            }
            if device.manage {
                badge(ui, "Managed by service", MUTED);
            }
            if let Some(hdmi) = device.hdmi {
                badge(ui, &format!("Preferred HDMI {hdmi}"), MUTED);
            }
            if paired {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_enabled(!busy, egui::Button::new("Pair again"))
                        .clicked()
                    {
                        work = Some(Work::Pair);
                    }
                });
            }
        });

        if let Some((name, description)) = &self.current_work {
            ui.horizontal(|ui| {
                ui.spinner();
                label(
                    ui,
                    if name == &device.name {
                        (*description).to_owned()
                    } else {
                        format!("{name} · {description}")
                    },
                );
            });
        }
        if let Some((notice, error)) = &tv.notice {
            ui.label(RichText::new(notice).color(if *error { DANGER } else { MINT }));
        }
        if !paired {
            panel(SURFACE, 16).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                heading(ui, "Pair this TV");
                label(
                    ui,
                    "Keep the TV awake and accept the pairing prompt with its remote.",
                );
                ui.add_enabled_ui(!busy, |ui| {
                    if primary(ui, "Pair TV", 112.0).clicked() {
                        work = Some(Work::Pair);
                    }
                });
            });
        } else {
            ui.add_enabled_ui(!busy, |ui| {
                ui.columns(2, |columns| {
                    let [left, right] = columns else {
                        unreachable!("two columns requested")
                    };
                    display_controls(left, tv, &mut work);
                    remote_controls(right, &mut work);
                });
            });
        }
        if let Some(dialog) = dialog {
            self.form_error = None;
            self.dialog = Some(dialog);
        }
        if let Some(work) = work {
            self.start(device.clone(), work, ctx);
        }
    }

    fn save_device(&mut self, draft: &DeviceDraft, ctx: &egui::Context) -> Result<()> {
        let device = draft.build()?;
        let name = device.name.clone();
        let mut candidate = self.config.devices.clone();
        if let Some(original) = &draft.original {
            let item = candidate
                .iter_mut()
                .find(|item| &item.name == original)
                .ok_or_else(|| anyhow::anyhow!("The TV was removed. Reload the configuration."))?;
            *item = device;
        } else {
            candidate.push(device);
        }
        self.persist(candidate, self.config.automation.clone())?;
        self.tv.remove(&name);
        self.select(&name, ctx);
        Ok(())
    }

    fn persist(
        &mut self,
        devices: Vec<Device>,
        automation: crate::config::Automation,
    ) -> Result<()> {
        let config = Config {
            devices,
            automation,
        };
        self.file.save(&config)?;
        self.config = config;
        Ok(())
    }

    fn keep_on_error(&mut self, dialog: Dialog, result: Result<()>) {
        if let Err(error) = result {
            self.form_error = Some(format!("{error:#}"));
            self.dialog = Some(dialog);
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        match dialog {
            Dialog::Device(mut draft) => {
                let mut remove = false;
                let title = if draft.original.is_some() {
                    "Edit TV"
                } else {
                    "Add TV"
                };
                let response = editor::form(ctx, title, self.form_error.as_deref(), |ui| {
                    draft.render(ui);
                    if draft.original.is_some() {
                        ui.separator();
                        remove = ui
                            .button(RichText::new("Remove TV…").color(DANGER))
                            .clicked();
                    }
                });
                if remove && let Some(name) = draft.original.take() {
                    self.form_error = None;
                    self.dialog = Some(Dialog::Remove(name));
                    return;
                }
                match response {
                    DialogAction::None => self.dialog = Some(Dialog::Device(draft)),
                    DialogAction::Cancel => {}
                    DialogAction::Save => {
                        let result = self.save_device(&draft, ctx);
                        self.keep_on_error(Dialog::Device(draft), result);
                    }
                }
            }
            Dialog::Automation(mut draft) => {
                let mut reload = false;
                let response = editor::form(
                    ctx,
                    "Automation settings",
                    self.form_error.as_deref(),
                    |ui| {
                        draft.render(ui, &self.file.path);
                        reload = ui
                            .add_enabled(
                                self.current_work.is_none(),
                                egui::Button::new("Reload configuration"),
                            )
                            .clicked();
                    },
                );
                if reload {
                    self.reload(ctx);
                    return;
                }
                match response {
                    DialogAction::None => self.dialog = Some(Dialog::Automation(draft)),
                    DialogAction::Cancel => {}
                    DialogAction::Save => {
                        let result = draft.build().and_then(|automation| {
                            self.persist(self.config.devices.clone(), automation)
                        });
                        self.keep_on_error(Dialog::Automation(draft), result);
                    }
                }
            }
            Dialog::Remove(name) => {
                let response = egui::Modal::new(egui::Id::new("remove tv")).show(ctx, |ui| {
                    ui.set_width(340.0);
                    heading(ui, format!("Remove {name}?"));
                    label(ui, "This removes the TV from this configuration.");
                    if let Some(error) = &self.form_error {
                        ui.label(RichText::new(error).color(DANGER));
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .button(RichText::new("Remove TV").color(DANGER))
                            .clicked()
                        {
                            DialogAction::Save
                        } else if ui.button("Cancel").clicked() {
                            DialogAction::Cancel
                        } else {
                            DialogAction::None
                        }
                    })
                    .inner
                });
                if response.should_close() || matches!(response.inner, DialogAction::Cancel) {
                    return;
                }
                if matches!(response.inner, DialogAction::Save) {
                    let devices = self
                        .config
                        .devices
                        .iter()
                        .filter(|device| device.name != name)
                        .cloned()
                        .collect();
                    let result = self.persist(devices, self.config.automation.clone());
                    if result.is_ok() {
                        self.tv.remove(&name);
                        self.selected = None;
                        if let Some(device) = self.config.devices.first() {
                            self.select(&device.name.clone(), ctx);
                        }
                    }
                    self.keep_on_error(Dialog::Remove(name), result);
                } else {
                    self.dialog = Some(Dialog::Remove(name));
                }
            }
            Dialog::Discover => self.discovery_dialog(ctx),
            Dialog::Apps { name, apps, query } => self.apps_dialog(ctx, name, apps, query),
        }
    }

    fn discovery_dialog(&mut self, ctx: &egui::Context) {
        enum Choice {
            Wait,
            Close,
            Rescan,
            Add(Option<Ipv4Addr>),
        }

        let response = egui::Modal::new(egui::Id::new("discover tvs")).show(ctx, |ui| {
            ui.set_width(405.0);
            heading(ui, "Discover TVs");
            if self.scanning {
                ui.horizontal(|ui| {
                    ui.spinner();
                    label(ui, "Scanning the local network…");
                });
            }
            let mut choice = Choice::Wait;
            match &self.discovered {
                Some(Ok(addresses)) if addresses.is_empty() => {
                    label(
                        ui,
                        "No LG TVs responded. Keep your TV on or enter its IP address.",
                    );
                }
                Some(Ok(addresses)) => {
                    egui::ScrollArea::vertical()
                        .max_height(280.0)
                        .show(ui, |ui| {
                            for address in addresses {
                                ui.horizontal(|ui| {
                                    ui.monospace(address.to_string());
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let known = self
                                            .config
                                            .devices
                                            .iter()
                                            .any(|device| device.address == *address);
                                        if known {
                                            badge(ui, "Already added", MUTED);
                                        } else if ui.button("Add TV").clicked() {
                                            choice = Choice::Add(Some(*address));
                                        }
                                    });
                                });
                            }
                        });
                }
                Some(Err(error)) => {
                    ui.label(RichText::new(format!("{error:#}")).color(DANGER));
                }
                None => {}
            }
            ui.horizontal(|ui| {
                if ui.button("Add by IP").clicked() {
                    choice = Choice::Add(None);
                }
                if ui
                    .add_enabled(!self.scanning, egui::Button::new("Scan again"))
                    .clicked()
                {
                    choice = Choice::Rescan;
                }
                if ui.button("Close").clicked() {
                    choice = Choice::Close;
                }
            });
            choice
        });
        if response.should_close() {
            return;
        }
        match response.inner {
            Choice::Wait => self.dialog = Some(Dialog::Discover),
            Choice::Close => {}
            Choice::Rescan => self.scan(ctx),
            Choice::Add(address) => {
                let mut draft = DeviceDraft::default();
                if let Some(address) = address {
                    draft.address = address.to_string();
                }
                self.form_error = None;
                self.dialog = Some(Dialog::Device(draft));
            }
        }
    }

    fn apps_dialog(
        &mut self,
        ctx: &egui::Context,
        name: String,
        apps: Vec<InstalledApp>,
        mut query: String,
    ) {
        let mut launch = None;
        let response = egui::Modal::new(egui::Id::new("tv apps")).show(ctx, |ui| {
            ui.set_width(395.0);
            heading(ui, format!("Apps on {name}"));
            ui.add(
                egui::TextEdit::singleline(&mut query)
                    .hint_text("Search apps")
                    .desired_width(f32::INFINITY),
            );
            let filter = query.trim().to_lowercase();
            let mut matched = false;
            egui::ScrollArea::vertical()
                .max_height(340.0)
                .show(ui, |ui| {
                    for app in apps
                        .iter()
                        .filter(|app| app.title.to_lowercase().contains(&filter))
                    {
                        matched = true;
                        if ui
                            .add_sized([ui.available_width(), 36.0], egui::Button::new(&app.title))
                            .clicked()
                        {
                            launch = Some(app.id.clone());
                        }
                    }
                });
            if !matched {
                label(
                    ui,
                    if apps.is_empty() {
                        "The TV did not report any launchable apps."
                    } else {
                        "No matching apps."
                    },
                );
            }
            ui.button("Close").clicked()
        });
        if let Some(id) = launch {
            if let Some(device) = self
                .config
                .devices
                .iter()
                .find(|device| device.name == name)
                .cloned()
            {
                self.start(
                    device,
                    Work::Control(Command::Launch { id }, "App opened."),
                    ctx,
                );
            }
        } else if !response.should_close() && !response.inner {
            self.dialog = Some(Dialog::Apps { name, apps, query });
        }
    }
}

impl eframe::App for Desktop {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.draw(ctx);
    }
}

impl Desktop {
    fn draw(&mut self, ctx: &egui::Context) {
        self.receive(ctx);
        self.header(ctx);
        self.sidebar(ctx);
        self.content(ctx);
        self.dialogs(ctx);
    }
}

fn display_controls(ui: &mut Ui, tv: &mut TvState, work: &mut Option<Work>) {
    panel(SURFACE, 15).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        heading(ui, "Power & inputs");
        ui.horizontal(|ui| {
            if primary(ui, "Power on", 106.0).clicked() {
                *work = Some(Work::Control(Command::PowerOn, "TV is awake."));
            }
            if secondary(ui, "Power off", 102.0).clicked() {
                *work = Some(Work::Control(Command::PowerOff, "TV powered off."));
            }
        });
        ui.horizontal(|ui| {
            if secondary(ui, "Screen on", 106.0).clicked() {
                *work = Some(Work::Control(Command::ScreenOn, "Screen turned on."));
            }
            if secondary(ui, "Screen off", 102.0).clicked() {
                *work = Some(Work::Control(Command::ScreenOff, "Screen turned off."));
            }
        });
        ui.separator();
        label(ui, "HDMI input");
        ui.horizontal(|ui| {
            for input in 1..=4 {
                if secondary(ui, &input.to_string(), 46.0)
                    .on_hover_text(format!("Switch to HDMI {input}"))
                    .clicked()
                {
                    *work = Some(Work::Control(
                        Command::Hdmi { input },
                        "HDMI input selected.",
                    ));
                }
            }
        });
        ui.separator();
        heading(ui, "Audio");
        ui.horizontal(|ui| {
            ui.spacing_mut().slider_width = (ui.available_width() - 115.0).clamp(70.0, 170.0);
            if let Some(original) = tv.volume {
                let mut value = tv.volume_draft.unwrap_or(original);
                let slider = ui.add(egui::Slider::new(&mut value, 0..=100).suffix("%"));
                if slider.changed() {
                    tv.volume_draft = Some(value);
                }
                if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                    if value != original {
                        *work = Some(Work::Control(
                            Command::Volume { level: Some(value) },
                            "Volume set.",
                        ));
                    } else {
                        tv.volume_draft = None;
                    }
                }
            } else if ui.button("Read volume").clicked() {
                *work = Some(Work::Refresh);
            }
            if secondary(
                ui,
                if tv.mute == Some(true) {
                    "Unmute"
                } else {
                    "Mute"
                },
                76.0,
            )
            .clicked()
            {
                let mode = if tv.mute == Some(true) {
                    Switch::Off
                } else {
                    Switch::On
                };
                *work = Some(Work::Control(Command::Mute { mode }, "Audio updated."));
            }
        });
    });
}

fn remote_controls(ui: &mut Ui, work: &mut Option<Work>) {
    panel(SURFACE, 15).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        heading(ui, "Remote");
        remote_row(ui, 58.0, |ui| key(ui, "Up", "UP", 58.0, work));
        remote_row(ui, 190.0, |ui| {
            key(ui, "Left", "LEFT", 58.0, work);
            key(ui, "OK", "ENTER", 58.0, work);
            key(ui, "Right", "RIGHT", 58.0, work);
        });
        remote_row(ui, 58.0, |ui| key(ui, "Down", "DOWN", 58.0, work));
        ui.add_space(10.0);
        ui.separator();
        remote_row(ui, 190.0, |ui| {
            key(ui, "Back", "BACK", 91.0, work);
            key(ui, "Home", "HOME", 91.0, work);
        });
        remote_row(ui, 190.0, |ui| {
            if secondary(ui, "Open an app", 190.0).clicked() {
                *work = Some(Work::Apps);
            }
        });
    });
}

fn remote_row(ui: &mut Ui, width: f32, content: impl FnOnce(&mut Ui)) {
    let margin = ((ui.available_width() - width) / 2.0).max(0.0);
    ui.horizontal(|ui| {
        ui.add_space(margin);
        content(ui);
    });
}

fn key(ui: &mut Ui, title: &str, key: &str, width: f32, work: &mut Option<Work>) {
    if secondary(ui, title, width).clicked() {
        *work = Some(Work::Control(
            Command::Button {
                key: key.to_owned(),
            },
            "Remote button sent.",
        ));
    }
}

fn power_label(paired: bool, power: Option<&str>) -> (&str, egui::Color32) {
    if !paired {
        return ("Pairing required", AMBER);
    }
    match power {
        Some("Active") => ("TV on", MINT),
        Some("Screen Off") => ("Screen off", AMBER),
        Some(power) => (power, MUTED),
        None => ("Status unavailable", MUTED),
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

fn installed_apps(payload: &Value) -> Vec<InstalledApp> {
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

#[cfg(test)]
mod tests;
