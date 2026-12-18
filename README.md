# keybox-winch

> ESP32 firmware in Rust (ESP-IDF), scaffolded from [iotemplate](https://github.com/shba007/iotemplate).

## Quick Start

```bash
scripts/dev.sh setup   # tooling, git hooks, creates .env
scripts/dev.sh flash   # build + flash + serial monitor (port auto-detected; ESPFLASH_PORT=COM3 to pin one)
```

The board is its own Wi-Fi access point (see "Network and OTA"). Build-time settings (the admin token for `scripts/dev.sh ota`) live in `.env`, which is git-ignored and created from `.env.example` by `scripts/dev.sh setup`.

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

## Web app

A dark, minimal control page: a glowing pulley and key basket that travel along a depth ruler, a large depth readout and
three round controls (lower / stop / raise), with the session timer as a ring around the lock button. The board has no position sensor, so it dead-reckons the depth from how long the motor has run and keeps the estimate, and the calibration, in its own flash (NVS keys `pos` and `travel`), so every phone sees the same values. The first time the board is used, and whenever you tap the small **CAL** button, a two-step calibration measures the real travel time: raise the basket to the top and press *Set top* (the board starts timing), lower it to the ground and press *Set bottom* (the board stores the time). Until calibrated it assumes a 50 s trip. The page is gzipped into the firmware (`firmware/build.rs`) and served with
`Content-Encoding: gzip`. Both OTA slots in `firmware/partitions.csv` are 1984 KB (they fill the 4 MB flash); a board
flashed with the older, smaller table needs one USB flash (`scripts/dev.sh flash`) before it can take this image over OTA.

`web/rive/` holds an earlier Rive version of the scene (see its README); it is not used by the app, because a `.riv`
published on the free Rive plan opens with Rive's splash screen.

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

## Network and OTA

- **Access point only.** The board never joins another network. It always hosts the WPA2 Wi-Fi `keybox-winch` (password `keybox-winch@123`) at a fixed address: join it from a phone and open **http://192.168.1.1** (a DNS catch-all and redirect make most phones open it by themselves). No router or internet is needed; `bun run dev` proxies `/api` to `http://192.168.1.1` (override with `VITE_DEVICE_URL`).
- **Updating from the board's own page.** `http://192.168.1.1/admin` (the web app's firmware card does the same) offers two ways:
  - **Check / Update**: needs internet, which this access-point-only board does not have, so it will report an error. Use Upload.
  - **Upload**: choose a `.ota.bin` and give the admin token (`OTA_TOKEN` from the `.env` the firmware was built with).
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
| `scripts/dev.sh ota`       | Update the board over its Wi-Fi                                               |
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
