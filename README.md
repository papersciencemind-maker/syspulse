# SysPulse

Lightweight native system monitor and process manager for Linux Mint / Ubuntu / Debian, written in Rust (GTK3 + Cairo, single binary).

## Features
- **Processes** — grouped by app, CPU / memory / disk I/O / network / GPU+VRAM per process, search (`Ctrl+F`), End Task and Force Kill (both ask first).
- **Performance** — CPU (per core, temperature), memory, disk, network and multi-GPU graphs.
- **Startup**, **Services** (systemd, system and user) and **Details** (flat table or tree, Pause/Resume, Renice).
- Slow actions (password prompts, `systemctl`, `journalctl`) run in the background, so the window never freezes.
- PIDs 0, negatives, 1 and SysPulse itself are never signalled; privileged actions re-check that a PID still names the same process after you authorize.
- Light / Dark / Auto appearance (switch in the title bar; only SysPulse changes, never the system theme). Remembers window size, tab, refresh rate and the sort column of the Processes and Details tables.

## Install
```bash
cd rust && cargo build --release && ./build_deb.sh
sudo apt install "../dist/syspulse_<version>_amd64.deb"
```

## Ctrl+Shift+Esc
```bash
syspulse --install-shortcut   # Cinnamon, current user only
syspulse --remove-shortcut
```
A second launch raises the already open window (`syspulse --new-instance` opens another).

## Notes
- The package gives `intel_gpu_top` and `nethogs` (if installed) file capabilities so GPU and per-process network figures work without root. This applies machine-wide and is removed when SysPulse is removed.
- Settings live in `~/.config/syspulse/config.ini`.
- `legacy-python/` holds the earlier Python prototype (Mint Task Manager); it is not part of SysPulse.

## Develop
```bash
cd rust && cargo test && cargo clippy --release
```

## License
MIT, see `LICENSE`.
