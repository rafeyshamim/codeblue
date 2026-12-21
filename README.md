# codeblue

Server health in your terminal: a live view, a one-shot check for scripts, and
your own limits for what is "critical". One small Rust program for Linux. No
root, no open port, no database.

Email alerts and reports are planned, not built yet.

## Build

```sh
cargo build --release
install -m755 target/release/codeblue ~/.local/bin/codeblue
```

## Use

```sh
codeblue                 # live view
codeblue check           # check once
codeblue check --json    # the same, for scripts
codeblue config          # create or check ~/.config/codeblue/config.toml
codeblue --config my.toml check
```

Exit codes of `check`: 0 ok, 1 warning, 2 critical, 3 unknown or codeblue failed.

| Key in the live view | Action |
|---|---|
| `c` / `m` | sort processes by CPU / memory |
| `p` or `space` | pause / go on |
| `+` / `-` | update faster / slower |
| `t` | next color theme |
| `?` | help |
| `q` | quit |

On the bars, `│` marks your warning limit and `┃` your critical limit.

## Settings

Run `codeblue config`, then edit the file. You only need the lines you change:

```toml
[cpu]
critical = 95

[disk]
paths = ["/", "/home"]

[theme]
preset = "nord"        # codeblue | riff | nord | gruvbox | mono | terminal
accent = "#ff8800"     # change a single color
```

All settings with their defaults: [`src/config/default.toml`](src/config/default.toml).

## What is measured

| Check | Meaning |
|---|---|
| CPU | busy time of all cores together; waiting for a disk does not count |
| Memory | used memory; the disk cache counts as free |
| Swap | used swap |
| Load | 5 minute load average divided by the cores; about 1.0 = fully busy |
| Disk | used space or used inodes, whichever is higher |
| CPU heat | hottest CPU sensor (off by default) |

A check that cannot be read is "unknown", never "ok".

## Measured cost of the live view

About 4.6 MB RAM and 0.35% of one core (16 cores, about 400 processes, 2 s updates).

## Learn the code

[`docs/GUIDE.md`](docs/GUIDE.md) explains every file (in Hinglish).
