# keybox-winch

> ESP32 firmware in Rust (ESP-IDF), scaffolded from [iotemplate](https://github.com/shba007/iotemplate).

## Quick Start

```bash
scripts/dev.sh setup   # tooling, git hooks, creates .env
scripts/dev.sh flash   # build + flash + serial monitor (port auto-detected; ESPFLASH_PORT=COM3 to pin one)
```

Wi-Fi is set up on the board at first boot (see "Network, mDNS and OTA"). Build-time settings (the admin token for `scripts/dev.sh ota`) live in `.env`, which is git-ignored and created from `.env.example` by `scripts/dev.sh setup`.

## Schematic

One H-bridge channel reverses a small DC motor on the pulley (lower / raise the key box). `GPIO26` = `IN1`, `GPIO27` =
`IN2`; both low stops the motor. The firmware caps a run at 50 s. The exact driver board is not recorded in this repo;
any L298N / L9110 / DRV8833-class bridge with two logic inputs works, so size it for your motor's stall current.

![keybox-winch wiring schematic](./assets/schematic.svg)

Source: [`assets/schematic.dot`](./assets/schematic.dot) ([Graphviz](https://graphviz.org), plain text). Edit it, then re-render with
`dot -Tsvg assets/schematic.dot -o assets/schematic.svg`. Blue = logic, red = power, black = ground, orange = motor,
purple dashed = wireless.

![keybox-winch pinout](./assets/pinout.svg)

Pinout overlay on the ESP32-DevKitC board art ([`assets/pinout.svg`](./assets/pinout.svg), editable SVG; open it full size to zoom).

| Pin    | Driver input | Effect when high |
| :----- | :----------- | :--------------- |
| GPIO26 | IN1          | Raise            |
| GPIO27 | IN2          | Lower            |
| GND    | GND          | Shared with the motor supply ground |

## Layout

```text
├── .cargo-husky/     # git hooks (`pre-commit`, `commit-msg`) installed by cargo-husky
├── .github/          # CI/CD workflows (`integrate`, `release`, `deploy`)
├── firmware/         # the ESP32 crate (target `xtensa-esp32-espidf`, toolchain `esp`)
├── hooks/            # empty host crate whose only job is to install the git hooks
├── scripts/          # setup / build / flash / monitor / check / release helpers
├── web/              # Svelte + TypeScript + Tailwind frontend
├── cog.toml          # commit types, bump + changelog rules
└── .env.example      # build-time settings; copy to .env (git-ignored)
```

## Network, mDNS and OTA

- **First-run Wi-Fi setup.** No credentials are built in. On first boot (or when the saved network can't be joined) the board opens a Wi-Fi network named `keybox-winch-setup` (password `keybox-winch@123`) with a captive portal: join it from a phone, then open **http://192.168.1.1** if the page does not appear by itself, pick your network from the scan list, type the password and optionally an *admin token*, then save. The board reboots and joins; the credentials live in flash and survive updates. If the saved network is unreachable the portal comes back and the board retries it every 5 minutes. Use `http://keybox-winch.local/admin` → **Forget Wi-Fi** (needs the token) to start over.
- **mDNS.** Once online the board is `http://keybox-winch.local` (hostname = crate name, `firmware/src/mdns.rs`). `bun run dev` proxies to it; set `VITE_DEVICE_URL=http://<ip>` if your network blocks mDNS.
- **Updating from the board's own page.** `http://keybox-winch.local/admin` (the web app's firmware card does the same) offers two ways:
  - **Check / Update**: the board looks up the project's latest GitHub release, downloads `keybox-winch-<tag>.ota.bin` over HTTPS and flashes it. No token needed, since it can only install the official release.
  - **Upload**: choose a `.ota.bin` and give the admin token (the one from the setup portal, or `OTA_TOKEN` from `.env` for locally built firmware).
- **Updating from the terminal.** `scripts/dev.sh ota` builds and uploads (`--release[=tag]` uploads a published image instead); `scripts/dev.sh install` flashes a published release over USB.
- **Rollback.** A new image is marked valid once it boots and serves HTTP. Automatic bootloader rollback is not enabled: if a bad image boots but never serves, reflash over USB.
- **Serial port.** `scripts/dev.sh flash` and `monitor` auto-detect the port (`espflash` matches known dev-board USB chips and asks if there are several). `scripts/dev.sh ports` lists them; `ESPFLASH_PORT=COM3` pins one.

## Scripts

| Script                     | Purpose                                                                   |
| :------------------------- | :------------------------------------------------------------------------ |
| `scripts/dev.sh setup`     | Install tooling, install git hooks, create `.env`                       |
| `scripts/dev.sh build`     | Build `web/` (if present) and the firmware (`--release` supported)        |
| `scripts/dev.sh install [tag]` | Flash a published GitHub release (latest by default) over USB, checksum-verified, no toolchain build |
| `scripts/dev.sh ports`     | List detected serial ports                                                |
| `scripts/dev.sh ota`       | Update the board over Wi-Fi                                               |
| `scripts/dev.sh flash`     | Build, flash, open the serial monitor                                     |
| `scripts/dev.sh monitor`   | Serial monitor only                                                       |
| `scripts/dev.sh check`     | What CI runs: fmt, clippy `-D warnings`, release build                    |
| `scripts/release.sh`       | Version sync and release notes (used by `cog bump` and CI)                |

Build output stays in the project: `firmware/target` and `firmware/.embuild` (both git-ignored). See the
[template README](https://github.com/shba007/iotemplate#troubleshooting) if a Windows path-length error appears.

## Git hooks and CI/CD

- `pre-commit`: gitleaks, then rustfmt on staged files (`HUSKY_CLIPPY=1` adds clippy).
- `commit-msg`: [Conventional Commits](https://www.conventionalcommits.org), checked by `cog verify`.
- GitHub Actions: `integrate.yml` (checks + release PR), `release.yml` (GitHub Release), `deploy.yml` (firmware assets).

## Releasing

Work on `develop` with Conventional Commits. A green push opens a `ci(release): update version` PR (`cog bump`); merge it,
then promote `develop` to `main` with a **merge commit**. `release.yml` publishes the GitHub Release and `deploy.yml`
attaches the firmware (`.elf`, merged `.bin`, checksums). One-time setup: a `GH_PAT` secret and "Allow GitHub Actions to
create pull requests". Full description: [iotemplate README](https://github.com/shba007/iotemplate/blob/main/README.md#releasing).
