# LGTV Buddy

Control LG webOS TVs from Linux — with a native desktop remote, a scriptable CLI, and automatic power management for TVs used as PC monitors.

A Rust port of [LGTV Companion](https://github.com/JPersson77/LGTVCompanion) built for Linux (Wayland, X11, and systemd).

![LGTV Buddy desktop dashboard](docs/dashboard.png)

## Features

- **Desktop remote (`gui`)**: Fast native Linux UI built with [GPUI](https://gpui.rs/) (Wayland & X11). Control power, screen blanking, HDMI inputs, volume, mute, remote D-pad, and searchable TV apps.
- **Scriptable CLI**: Run any TV action from the terminal or scripts with structured JSON output per device.
- **PC monitor automation (`daemon`)**: Automatically wake your TV on boot/resume and power it off on sleep/shutdown via `systemd-logind`, blank on desktop idle, or track Linux DRM display connector state.
- **Input-aware protection**: Optionally skip automatic power-off when someone is watching another HDMI input or a webOS app (`only_when_on_hdmi`).
- **Multi-TV & secure pairing**: Discover TVs over SSDP, pair with the TV's on-screen prompt, and pin each TV's TLS certificate automatically.

---

## Before you start (TV setup)

On your LG TV, enable network wake so LGTV Buddy can turn it on from standby:

1. Open **Settings → General → Devices → External Devices → TV On With Mobile** (on older webOS versions: **Settings → Connection → Mobile Connection Management → TV On With Mobile**).
2. Enable **Turn on via Wi-Fi** (this also enables Wake-on-LAN over Ethernet).
3. Reserve a static IPv4 address for the TV in your router, and note the MAC address of the TV's active network interface (Ethernet or Wi-Fi).

---

## Desktop App

### 1. Install dependencies

Install a current stable Rust toolchain, your distribution's Vulkan driver, and the GPUI build dependencies:

<details>
<summary><strong>Debian / Ubuntu</strong></summary>

```sh
sudo apt install build-essential pkg-config libssl-dev libfontconfig1-dev \
  libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev
```

</details>

<details>
<summary><strong>Fedora</strong></summary>

```sh
sudo dnf install gcc pkg-config openssl-devel fontconfig-devel \
  wayland-devel libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel
```

</details>

<details>
<summary><strong>Arch Linux</strong></summary>

```sh
sudo pacman -S base-devel pkgconf openssl fontconfig wayland libxkbcommon libxkbcommon-x11 libxcb
```

</details>

### 2. Build and launch

From a checkout of this repository:

```sh
cargo install --locked --features gui --path .
lgtv-buddy gui
```

### 3. Add and pair your TV

1. Click **Discover TVs** to find LG TVs on your LAN, or **+** / **Add by IP** to enter an IP address manually.
2. Make sure the TV is awake, click **Pair TV**, and accept the pairing prompt with your physical remote.
3. Use **Edit TV** to configure Wake-on-LAN MAC addresses, default HDMI input on wake, and per-TV automation. Use **Automation settings** in the sidebar to configure boot-wake and idle blanking.

![Searchable TV app launcher](docs/apps.png)

> The desktop app and CLI share the same config and pairing state. Pass `--config` and `--state-dir` if you want to use a separate profile.

### Optional: Add a desktop launcher entry

With `lgtv-buddy` on your `PATH`:

```sh
install -Dm0644 packaging/io.github._0xdbg.LGTVBuddy.desktop \
  "${XDG_DATA_HOME:-$HOME/.local/share}/applications/io.github._0xdbg.LGTVBuddy.desktop"
```

---

## CLI Demonstrations

If you only need the CLI and daemon (no GUI or Vulkan dependencies), omit `--features gui`:

```sh
cargo install --locked --path .
```

### Discover and pair a TV

```sh
# Find LG webOS TVs on your local network
lgtv-buddy discover

# Copy the example config and edit your TV's IP & MAC address
config_dir="${XDG_CONFIG_HOME:-$HOME/.config}/lgtv-buddy"
mkdir -p "$config_dir"
cp -n config.example.json "$config_dir/config.json"
$EDITOR "$config_dir/config.json"

# Turn the TV on, run pair, and accept the prompt on the TV screen
lgtv-buddy -d desk pair
```

### Everyday TV control

```sh
# Power & panel control (screen-off keeps audio playing and wakes instantly)
lgtv-buddy -d desk power-on
lgtv-buddy -d desk screen-off
lgtv-buddy -d desk screen-on
lgtv-buddy -d desk power-off

# Inputs, audio, apps, and remote keys
lgtv-buddy -d desk hdmi 2
lgtv-buddy -d desk volume 20
lgtv-buddy -d desk mute on
lgtv-buddy -d desk apps
lgtv-buddy -d desk launch youtube.leanback.v4
lgtv-buddy -d desk button HOME
```

### Structured JSON output for scripting

Every network command outputs JSON keyed by device name and exits nonzero if any targeted TV fails. Omit `-d` to target all configured TVs, or repeat `-d` to target a subset (`-d desk -d living-room`).

```sh
$ lgtv-buddy -d desk status
{
  "desk": {
    "ok": true,
    "result": {
      "returnValue": true,
      "state": "Active"
    }
  }
}
```

```sh
# Check current volume with jq
lgtv-buddy -d desk volume | jq '.desk.result.volume'

# Send any raw webOS SSAP request
lgtv-buddy -d desk request settings/getSystemSettings \
  '{"category":"picture","keys":["backlight"]}'
```

### Command reference

| Command | Description |
| --- | --- |
| `gui` | Open the desktop control panel (requires `--features gui`) |
| `discover [--seconds N]` | Scan the LAN for webOS TVs via SSDP |
| `list` | List configured TVs |
| `pair` | Pair with an awake TV (accept the prompt on the TV) |
| `power-on` / `power-off` | Wake (and switch to configured HDMI) or power off the TV |
| `wake` | Send only a Wake-on-LAN magic packet |
| `screen-on` / `screen-off` | Turn the OLED/LCD panel on or off while keeping the TV running |
| `status` / `foreground` / `info` | Query power state, active app, or system/model info |
| `hdmi <1-4>` | Switch to HDMI 1–4 |
| `volume [0-100]` / `mute <on\|off>` | Read or set volume, or toggle mute |
| `apps` / `launch <id>` / `close <id>` | List, open, or close installed webOS apps |
| `button <KEY>` | Send a remote key (`HOME`, `BACK`, `UP`, `DOWN`, `LEFT`, `RIGHT`, `ENTER`, etc.) |
| `request <uri> [json]` | Send a custom webOS SSAP request |
| `event <sleep\|resume\|shutdown\|idle\|active>` | Trigger a single automation action from an external hook |
| `daemon` | Run the `systemd-logind` & DRM automation daemon |

Run `lgtv-buddy --help` or `lgtv-buddy <command> --help` for full options.

---

## Automatic Power (PC Monitor Mode)

When using an LG TV as a Linux monitor, the system service listens to `systemd-logind` and takes a delay inhibitor so it can reliably power off your TV before suspend or shutdown, and wake it back up when your PC resumes or boots.

### Install the systemd service

```sh
cargo build --release --locked
sudo install -m 0755 target/release/lgtv-buddy /usr/local/bin/lgtv-buddy
sudo install -Dm0644 systemd/lgtv-buddy.sysusers.conf /etc/sysusers.d/lgtv-buddy.conf
sudo systemd-sysusers /etc/sysusers.d/lgtv-buddy.conf

# Configure and pair as the dedicated lgtv-buddy service user
sudo install -Dm0644 config.example.json /etc/lgtv-buddy/config.json
sudoedit /etc/lgtv-buddy/config.json
sudo install -d -m 0700 -o lgtv-buddy -g lgtv-buddy /var/lib/lgtv-buddy
sudo -u lgtv-buddy lgtv-buddy \
  --config /etc/lgtv-buddy/config.json \
  --state-dir /var/lib/lgtv-buddy \
  -d desk pair

# Enable and start the daemon
sudo install -Dm0644 systemd/lgtv-buddy.service /etc/systemd/system/lgtv-buddy.service
sudo systemctl daemon-reload
sudo systemctl enable --now lgtv-buddy.service
journalctl -u lgtv-buddy.service -b
```

### Compositor idle hooks (Hyprland, Sway, etc.)

If your Wayland compositor doesn't update `logind` idle hints, you can trigger screen blanking directly from your idle daemon (for example, in `hypridle.conf` or `swayidle`):

```sh
# Blank the TV screen when idle, restore when active
lgtv-buddy event idle
lgtv-buddy event active
```

---

## Configuration

Default paths (can be overridden with `--config` / `LGTV_BUDDY_CONFIG` and `--state-dir` / `LGTV_BUDDY_STATE_DIR`):

- **Config**: `$XDG_CONFIG_HOME/lgtv-buddy/config.json` (fallback: `~/.config/lgtv-buddy/config.json`)
- **Pairing state**: `$XDG_STATE_HOME/lgtv-buddy` (fallback: `~/.local/state/lgtv-buddy`)

### Example `config.json`

```json
{
  "automation": {
    "wake_on_start": true,
    "idle_seconds": 600
  },
  "devices": [
    {
      "name": "desk",
      "address": "192.168.1.50",
      "macs": ["00:11:22:33:44:55"],
      "manage": true,
      "hdmi": 1,
      "only_when_on_hdmi": true
    }
  ]
}
```

### Device fields

| Field | Description |
| --- | --- |
| `name`, `address` | **Required.** Device identifier (ASCII letters, digits, `_`, `-`) and IPv4 address. |
| `macs` | Ethernet or Wi-Fi MAC addresses for Wake-on-LAN. Required when `manage` is `true`. |
| `wake_to` | Optional Wake-on-LAN target (`IP:port`). Defaults to `255.255.255.255:9`; try your subnet broadcast (e.g. `192.168.1.255:9`) if wake fails. |
| `manage` | Opt this TV into automatic wake/power/idle management. Defaults to `false`. |
| `hdmi` | Optional HDMI input (`1`–`4`) selected automatically on `power-on` and automatic wake. |
| `only_when_on_hdmi` | Only power off or blank the TV automatically if its configured `hdmi` input is active. Defaults to `false`. |
| `connector` | Optional Linux DRM connector (e.g. `card1-HDMI-A-1` from `/sys/class/drm/*/enabled`). Powers the TV on/off as the display output is enabled/disabled. |
| `plaintext`, `port` | Defaults to TLS on port `3001`. Older webOS TVs can set `"plaintext": true` (default port `3000`). `port` overrides either default. |

### Automation fields

- `automation.wake_on_start`: Set to `true` to wake managed TVs whenever the daemon starts (including on boot). Resume wake is always enabled for managed TVs.
- `automation.idle_seconds`: Blank managed TVs after all active local graphical sessions report idle for this many seconds.

### Security & certificate pinning

Pairing pins each TV's self-signed TLS certificate on first use and stores its pairing key in a user-only file (`0600`). Pair on a trusted LAN. If a TV firmware update or factory reset changes its certificate, verify the TV's IP before removing its saved per-device JSON file in `--state-dir` and pairing again.

---

## Troubleshooting

- **Discovery finds nothing**: Make sure your PC and TV are on the same LAN/VLAN and UDP multicast isn't blocked. You can always add the TV by its IP address from your router or TV network settings.
- **TV won't wake up**: Confirm **TV On With Mobile → Turn on via Wi-Fi** is enabled on the TV, verify the MAC address matches the active interface, and try setting `wake_to` to your subnet broadcast address. Note that some LG OLED models ignore wake packets during an active pixel refresh.
- **Scope note**: LGTV Buddy provides a Linux desktop app, CLI, and system service. The upstream Windows named-pipe API, streaming integration, and model-specific Luna settings commands are outside its current scope. Available apps, power states, and SSAP commands vary by TV model and webOS version.

---

## Development

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-features
```

The registration manifests are from [LGTV Companion's webOS definitions](https://github.com/JPersson77/LGTVCompanion/blob/a37d054296d4957d607d8509272ad211d4a44e50/Common/lg_api.h). Both projects use the [MIT license](LICENSE).
