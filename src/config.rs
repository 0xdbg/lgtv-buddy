use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
#[cfg(feature = "gui")]
use serde::Serialize;
use std::{
    env, fs,
    net::{Ipv4Addr, SocketAddrV4},
    path::{Path, PathBuf},
};

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "gui", derive(Serialize))]
pub struct Config {
    pub devices: Vec<Device>,
    #[serde(default)]
    pub automation: Automation,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(feature = "gui", derive(Serialize))]
pub struct Automation {
    pub wake_on_start: bool,
    pub idle_seconds: Option<u64>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "gui", derive(Serialize))]
pub struct Device {
    pub name: String,
    pub address: Ipv4Addr,
    #[serde(default)]
    pub macs: Vec<String>,
    #[serde(default)]
    pub wake_to: Option<SocketAddrV4>,
    #[serde(default)]
    pub plaintext: bool,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub manage: bool,
    pub hdmi: Option<u8>,
    #[serde(default)]
    pub only_when_on_hdmi: bool,
    pub connector: Option<String>,
}

impl Device {
    pub fn port(&self) -> u16 {
        self.port
            .unwrap_or(if self.plaintext { 3000 } else { 3001 })
    }

    pub fn connector_active(&self) -> Result<bool> {
        let Some(connector) = &self.connector else {
            return Ok(true);
        };
        let path = Path::new("/sys/class/drm").join(connector).join("enabled");
        Ok(fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?
            .trim()
            == "enabled")
    }
}

impl Config {
    pub fn read(path: &Path) -> Result<Self> {
        let data = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let config = Self::parse(&data)
            .with_context(|| format!("invalid configuration in {}", path.display()))?;
        ensure!(!config.devices.is_empty(), "configure at least one device");
        Ok(config)
    }

    pub fn parse(data: &[u8]) -> Result<Self> {
        let config: Self = serde_json::from_slice(data)?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.automation.idle_seconds != Some(0),
            "idle_seconds must be positive"
        );
        let mut names = std::collections::HashSet::new();
        for device in &self.devices {
            ensure!(
                valid_name(&device.name),
                "invalid device name {:?}",
                device.name
            );
            ensure!(
                names.insert(&device.name),
                "duplicate device name {:?}",
                device.name
            );
            ensure!(
                device.hdmi.is_none_or(|hdmi| (1..=4).contains(&hdmi)),
                "{}: HDMI must be 1–4",
                device.name
            );
            ensure!(
                !device.only_when_on_hdmi || device.hdmi.is_some(),
                "{}: only_when_on_hdmi requires hdmi",
                device.name
            );
            ensure!(device.port() > 0, "{}: port must be positive", device.name);
            ensure!(
                !device.manage || !device.macs.is_empty(),
                "{}: managed devices require at least one MAC address",
                device.name
            );
            if let Some(connector) = &device.connector {
                ensure!(
                    valid_name(connector),
                    "{}: invalid DRM connector name",
                    device.name
                );
            }
            for mac in &device.macs {
                parse_mac(mac).with_context(|| format!("{}: invalid MAC {mac:?}", device.name))?;
            }
        }
        Ok(())
    }

    pub fn select(&self, names: &[String]) -> Result<Vec<&Device>> {
        if names.is_empty() {
            return Ok(self.devices.iter().collect());
        }
        for name in names {
            ensure!(
                self.devices.iter().any(|device| &device.name == name),
                "unknown device {name:?}"
            );
        }
        Ok(self
            .devices
            .iter()
            .filter(|device| names.contains(&device.name))
            .collect())
    }
}

fn valid_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 100
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

pub fn default_dir(variable: &str, fallback: &str) -> Result<PathBuf> {
    if let Some(path) = env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        return Ok(path.join("lgtv-buddy"));
    }
    Ok(PathBuf::from(
        env::var_os("HOME").context("HOME is unset; specify --config and --state-dir")?,
    )
    .join(fallback)
    .join("lgtv-buddy"))
}

pub fn parse_mac(mac: &str) -> Result<[u8; 6]> {
    let separator = if mac.contains(':') { ':' } else { '-' };
    let components: Vec<_> = mac.split(separator).collect();
    if components.len() != 6
        || components
            .iter()
            .any(|part| part.len() != 2 || !part.bytes().all(|byte| byte.is_ascii_hexdigit()))
    {
        bail!("expected six colon- or hyphen-separated hex bytes");
    }
    let mut result = [0; 6];
    for (byte, part) in result.iter_mut().zip(components) {
        *byte = u8::from_str_radix(part, 16)?;
    }
    Ok(result)
}
