use crate::config::{Automation, Config, Device};
use anyhow::{Context, Result, ensure};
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

#[derive(Clone, Default)]
pub struct DeviceDraft {
    pub original: Option<String>,
    pub name: String,
    pub address: String,
    pub macs: String,
    pub hdmi: Option<u8>,
    pub manage: bool,
    pub guard: bool,
    pub connector: String,
    pub port: String,
    pub plaintext: bool,
    pub wake_to: String,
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
                .map_err(|_| anyhow::anyhow!("Enter an IPv4 address such as 192.168.1.50."))?,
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
}

#[derive(Clone)]
pub struct AutomationDraft {
    pub wake_on_start: bool,
    pub idle_seconds: String,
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
