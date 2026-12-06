use super::style::{DANGER, heading, label, primary, secondary};
use crate::config::{Automation, Config, Device};
use anyhow::{Context, Result, ensure};
use eframe::egui::{self, RichText, TextEdit, Ui};
use std::{
    fmt::Display,
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    str::FromStr,
};

pub struct ConfigFile {
    pub path: PathBuf,
    contents: Option<Vec<u8>>,
}

impl ConfigFile {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            contents: None,
        }
    }

    pub fn read(&mut self) -> Result<Config> {
        let data = read_optional(&self.path)?;
        let config = match &data {
            Some(data) => Config::parse(data)
                .with_context(|| format!("Cannot load {}", self.path.display()))?,
            None => Config::default(),
        };
        self.contents = data;
        Ok(config)
    }

    pub fn save(&mut self, config: &Config) -> Result<()> {
        config.validate()?;
        let current = read_optional(&self.path)?;
        ensure!(
            current == self.contents,
            "Configuration changed on disk. Reload it before saving."
        );
        let target = if current.is_some() {
            fs::canonicalize(&self.path)?
        } else {
            self.path.clone()
        };
        let parent = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent)?;
        let mut destination = tempfile::NamedTempFile::new_in(parent)?;
        let mut data = serde_json::to_vec_pretty(config)?;
        data.push(b'\n');
        destination.write_all(&data)?;
        destination.as_file().sync_all()?;
        // A separate systemd configuration may be readable by the service account.
        if current.is_some() {
            destination
                .as_file()
                .set_permissions(fs::metadata(&target)?.permissions())?;
        }
        destination.persist(target)?;
        self.contents = Some(data);
        Ok(())
    }
}

fn read_optional(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("Cannot read {}", path.display())),
    }
}

#[derive(Default)]
pub struct DeviceDraft {
    pub original: Option<String>,
    name: String,
    pub address: String,
    macs: String,
    hdmi: Option<u8>,
    manage: bool,
    guard: bool,
    connector: String,
    port: String,
    plaintext: bool,
    wake_to: String,
}

impl From<&Device> for DeviceDraft {
    fn from(device: &Device) -> Self {
        Self {
            original: Some(device.name.clone()),
            name: device.name.clone(),
            address: device.address.to_string(),
            macs: device.macs.join(", "),
            hdmi: device.hdmi,
            manage: device.manage,
            guard: device.only_when_on_hdmi,
            connector: device.connector.clone().unwrap_or_default(),
            port: device.port.map(|port| port.to_string()).unwrap_or_default(),
            plaintext: device.plaintext,
            wake_to: device
                .wake_to
                .map(|address| address.to_string())
                .unwrap_or_default(),
        }
    }
}

impl DeviceDraft {
    pub fn build(&self) -> Result<Device> {
        let hdmi = self.hdmi;
        let connector = self.connector.trim();
        Ok(Device {
            name: self.name.trim().to_owned(),
            address: self
                .address
                .trim()
                .parse()
                .context("Enter a valid IPv4 address.")?,
            macs: self
                .macs
                .split(|character: char| character == ',' || character.is_whitespace())
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .collect(),
            wake_to: parse_optional(&self.wake_to, "Wake destination")?,
            plaintext: self.plaintext,
            port: parse_optional(&self.port, "WebSocket port")?,
            manage: self.manage,
            hdmi,
            only_when_on_hdmi: self.guard && hdmi.is_some(),
            connector: (!connector.is_empty()).then(|| connector.to_owned()),
        })
    }

    pub fn render(&mut self, ui: &mut Ui) {
        ui.add_enabled_ui(self.original.is_none(), |ui| {
            field(ui, "Device name", &mut self.name, "Living-room");
        });
        field(ui, "IPv4 address", &mut self.address, "192.168.1.50");
        field(
            ui,
            "MAC addresses for Wake-on-LAN",
            &mut self.macs,
            "00:11:22:33:44:55",
        );
        ui.horizontal(|ui| {
            ui.label("Preferred HDMI input");
            egui::ComboBox::from_id_salt("preferred input")
                .selected_text(
                    self.hdmi
                        .map(|input| format!("HDMI {input}"))
                        .unwrap_or_else(|| "None".to_owned()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.hdmi, None, "None");
                    for input in 1..=4 {
                        ui.selectable_value(&mut self.hdmi, Some(input), format!("HDMI {input}"));
                    }
                });
        });
        ui.separator();
        ui.checkbox(&mut self.manage, "Manage this TV with the system service");
        ui.add_enabled_ui(self.hdmi.is_some(), |ui| {
            ui.checkbox(
                &mut self.guard,
                "Only power off or blank on the preferred HDMI input",
            );
        });
        egui::CollapsingHeader::new("Advanced connection settings")
            .default_open(
                self.plaintext
                    || !self.port.is_empty()
                    || !self.connector.is_empty()
                    || !self.wake_to.is_empty(),
            )
            .show(ui, |ui| {
                field(ui, "DRM connector", &mut self.connector, "card1-HDMI-A-1");
                field(
                    ui,
                    "Wake destination",
                    &mut self.wake_to,
                    "255.255.255.255:9",
                );
                field(ui, "WebSocket port", &mut self.port, "Default");
                ui.checkbox(
                    &mut self.plaintext,
                    "Use unencrypted WebSockets for a legacy TV",
                );
            });
    }
}

pub struct AutomationDraft {
    wake_on_start: bool,
    idle_seconds: String,
}

impl From<&Automation> for AutomationDraft {
    fn from(automation: &Automation) -> Self {
        Self {
            wake_on_start: automation.wake_on_start,
            idle_seconds: automation
                .idle_seconds
                .map(|seconds| seconds.to_string())
                .unwrap_or_default(),
        }
    }
}

impl AutomationDraft {
    pub fn build(&self) -> Result<Automation> {
        Ok(Automation {
            wake_on_start: self.wake_on_start,
            idle_seconds: parse_optional(&self.idle_seconds, "Idle delay")?,
        })
    }

    pub fn render(&mut self, ui: &mut Ui, path: &Path) {
        ui.checkbox(
            &mut self.wake_on_start,
            "Wake managed TVs when the service starts",
        );
        field(
            ui,
            "Blank when idle for this many seconds",
            &mut self.idle_seconds,
            "Disabled",
        );
        label(
            ui,
            "Idle detection uses the desktop’s systemd-logind idle hint.",
        );
        ui.separator();
        label(
            ui,
            "The service uses its own config unless configured to read this file. Restart the service after changing its configuration.",
        );
        label(ui, path.display().to_string());
    }
}

fn parse_optional<T: FromStr>(text: &str, field: &str) -> Result<Option<T>>
where
    T::Err: Display,
{
    let text = text.trim();
    if text.is_empty() {
        Ok(None)
    } else {
        text.parse()
            .map(Some)
            .map_err(|error| anyhow::anyhow!("{field}: {error}"))
    }
}

fn field(ui: &mut Ui, title: &str, value: &mut String, hint: &str) {
    let label = ui.label(title);
    ui.add_sized(
        [ui.available_width(), 33.0],
        TextEdit::singleline(value).hint_text(hint),
    )
    .labelled_by(label.id);
}

#[derive(Default)]
pub enum DialogAction {
    #[default]
    None,
    Cancel,
    Save,
}

pub fn form(
    ctx: &egui::Context,
    title: &str,
    error: Option<&str>,
    content: impl FnOnce(&mut Ui),
) -> DialogAction {
    let response = egui::Modal::new(egui::Id::new(title)).show(ctx, |ui| {
        ui.set_width(440.0);
        heading(ui, title);
        ui.add_space(3.0);
        egui::ScrollArea::vertical()
            .max_height((ctx.content_rect().height() - 150.0).max(200.0))
            .show(ui, content);
        if let Some(message) = error {
            ui.label(RichText::new(message).color(DANGER));
        }
        ui.add_space(6.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if primary(ui, "Save", 90.0).clicked() {
                DialogAction::Save
            } else if secondary(ui, "Cancel", 90.0).clicked() {
                DialogAction::Cancel
            } else {
                DialogAction::None
            }
        })
        .inner
    });
    if response.should_close() {
        DialogAction::Cancel
    } else {
        response.inner
    }
}
