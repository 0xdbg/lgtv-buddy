# LGTV Buddy

A Rust port of [LGTV Companion](https://github.com/JPersson77/LGTVCompanion) for Linux. It controls LG webOS televisions and can manage their power when they are used as PC displays.

- Discover TVs on the LAN, pair with the TV's on-screen prompt, and control multiple TVs.
- Use Wake-on-LAN, turn the screen or TV off, switch HDMI inputs, adjust audio, launch apps, and send remote buttons.
- Automate power on suspend, resume, shutdown, and reboot through systemd-logind. Optionally blank on desktop idle or manage a TV when its DRM connector changes.
- Script any CLI command with per-TV JSON output or send a custom webOS SSAP request.

## Desktop app

The optional Linux GUI uses [GPUI](https://gpui.rs/) and Vulkan. It opens on native Wayland when launched from a Wayland session. It also supports X11. Install your distribution’s Vulkan driver and the GPUI build dependencies first. On Debian or Ubuntu:

```sh
sudo apt install build-essential pkg-config libssl-dev libfontconfig1-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev
```

From a repository checkout:

```sh
cargo install --locked --features gui --path .
lgtv-buddy gui
```

Open **Discover TVs** to find a TV on your network, or use **Add by IP**. Keep the TV awake, choose **Pair TV**, and accept the prompt on its screen. The dashboard provides power, screen, HDMI, volume, mute, remote buttons, and an app picker. **Edit TV** configures Wake-on-LAN and per-TV automation. **Automation settings** edits the service’s boot-wake and idle policies.

The GUI shares the CLI's config and pairing state. Use `--config` and `--state-dir` to select another profile. See [Automatic power](#automatic-power) for installing the system service and its separate configuration.

To add a menu entry, install the following file with `lgtv-buddy` available on your desktop session's PATH.

```sh
install -Dm0644 packaging/io.github._0xdbg.LGTVBuddy.desktop \
  "${XDG_DATA_HOME:-$HOME/.local/share}/applications/io.github._0xdbg.LGTVBuddy.desktop"
```

## Build and pair

Install a current stable Rust toolchain, a C compiler, pkg-config, and OpenSSL development headers (`libssl-dev` on Debian/Ubuntu, `openssl-devel` on Fedora). On the TV, enable **TV On With Mobile** / **Turn on via Wi-Fi** for network wake, including with Ethernet. Use a reserved IPv4 address and the MAC address of the TV's active network interface.

```sh
cargo install --locked --path .
lgtv-buddy discover

config_dir="${XDG_CONFIG_HOME:-$HOME/.config}/lgtv-buddy"
mkdir -p "$config_dir"
cp -n config.example.json "$config_dir/config.json"
```

Edit the sample IP address and MAC for your TV. Turn it on and accept the prompt when you run `pair`.

```sh
lgtv-buddy -d desk pair
lgtv-buddy -d desk status
lgtv-buddy -d desk screen-off
lgtv-buddy -d desk screen-on
lgtv-buddy -d desk power-off
lgtv-buddy -d desk power-on
```

`-d` is repeatable. Without it, commands target every configured TV. Each network-control command returns a JSON object keyed by device name and exits nonzero if any command fails. Use `lgtv-buddy --help` for the available commands.

```sh
lgtv-buddy -d desk hdmi 2
lgtv-buddy -d desk volume 15
lgtv-buddy -d desk mute on
lgtv-buddy -d desk button HOME
lgtv-buddy -d desk request settings/getSystemSettings '{"category":"picture","keys":["backlight"]}'
```

## Configuration

`--config` and `--state-dir` override the file and pairing directory for a particular invocation. Their environment equivalents are `LGTV_BUDDY_CONFIG` and `LGTV_BUDDY_STATE_DIR`. The defaults use `$XDG_CONFIG_HOME/lgtv-buddy/config.json` and `$XDG_STATE_HOME/lgtv-buddy`, falling back to `~/.config` and `~/.local/state` respectively.

| Device field | Effect |
| --- | --- |
| `name`, `address` | Required. Names use ASCII letters, numbers, underscores, or hyphens. Addresses are IPv4. |
| `macs` | Ethernet or Wi-Fi MACs to wake. Required for managed TVs. |
| `wake_to` | Wake-on-LAN destination in `IP:port` format. Defaults to `255.255.255.255:9`. Try your subnet broadcast if needed. |
| `manage` | Enable automatic management. Defaults to false. |
| `hdmi` | Optional HDMI input from 1 to 4. Selected on automatic wake and `power-on`. |
| `only_when_on_hdmi` | Require the configured HDMI input to be in the foreground for automatic power-off or screen changes. Defaults to false. |
| `connector` | Optional Linux DRM connector such as `card1-HDMI-A-1`. Its `enabled` state controls topology automation. |
| `plaintext`, `port` | Defaults to TLS on 3001. A legacy TV can opt into unencrypted WebSockets with `"plaintext": true` (defaults to port 3000). `port` overrides either default. |

Pairing pins the TV's self-signed TLS certificate on first use and writes the pairing key to a user-only file. Pair on a trusted LAN. If a TV reset or firmware update changes its certificate, verify its IP and identity before removing its saved per-device JSON file and pairing again.

## Automatic power

Use the system service on a machine that runs systemd-logind. It takes a delay inhibitor so it can send power-off before sleep or shutdown. The sample config manages `desk` and guards power-off while another TV input or app is in use.

```sh
cargo build --release --locked
sudo install -m 0755 target/release/lgtv-buddy /usr/local/bin/lgtv-buddy
sudo install -Dm0644 systemd/lgtv-buddy.sysusers.conf /etc/sysusers.d/lgtv-buddy.conf
sudo systemd-sysusers /etc/sysusers.d/lgtv-buddy.conf
sudo install -Dm0644 config.example.json /etc/lgtv-buddy/config.json
sudoedit /etc/lgtv-buddy/config.json
sudo install -d -m 0700 -o lgtv-buddy -g lgtv-buddy /var/lib/lgtv-buddy
sudo -u lgtv-buddy lgtv-buddy --config /etc/lgtv-buddy/config.json --state-dir /var/lib/lgtv-buddy -d desk pair
sudo install -Dm0644 systemd/lgtv-buddy.service /etc/systemd/system/lgtv-buddy.service
sudo systemctl daemon-reload
sudo systemctl enable --now lgtv-buddy.service
journalctl -u lgtv-buddy.service -b
```

- Set `automation.wake_on_start` to true to wake managed TVs whenever the service starts, including on boot. Resume wake is always enabled for managed TVs.
- Set `automation.idle_seconds` to a positive number to blank when all active local graphical sessions have reported idle for that long. This depends on the desktop updating logind's idle hints. Alternatively, use `lgtv-buddy event idle` and `lgtv-buddy event active` with your compositor's idle hooks and corresponding config and pairing state.
- Set `connector` only if you want topology automation. Look at `/sys/class/drm/*/enabled` to identify a connector that follows your desktop's display state. When that connector turns off the daemon powers the TV off, and when it turns on the daemon wakes the TV.
- SSDP discovery and broadcast Wake-on-LAN typically need the PC and TV on the same LAN. If discovery returns nothing, use the IP address from the TV or router. Some LG OLED models refuse to wake during a pixel refresh.

LGTV Buddy provides a Linux desktop app, CLI, and system service. The upstream named-pipe API, streaming integration, and model-specific Luna settings commands are outside its current scope. webOS apps, power states, and SSAP command availability vary by TV model and firmware.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-features
```

The registration manifests are from [LGTV Companion's webOS definitions](https://github.com/JPersson77/LGTVCompanion/blob/a37d054296d4957d607d8509272ad211d4a44e50/Common/lg_api.h). Both projects use the [MIT license](LICENSE).
