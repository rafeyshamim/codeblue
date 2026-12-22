# codeblue

**Your server emails you before your users do.** A live view for your terminal,
your own limits, email alerts and daily reports, in one small Rust program for Linux.

[![CI](https://github.com/rafeyshamim/codeblue/actions/workflows/ci.yml/badge.svg)](https://github.com/rafeyshamim/codeblue/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

![The live view of codeblue](docs/live.svg)

- **Small:** one 3.6 MB file, 5 to 8 MB RAM. No database, no web page, no open port, no root.
- **Quiet:** one email when something stays bad, one when it is fine again. Short
  spikes, jumping values and restarts of codeblue send nothing extra.
- **More than CPU:** disks (and *when* they will be full), systemd services,
  websites, SSL certificates, ports, and any script of yours.
- **Yours:** every limit and every color is in one short settings file.

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/rafeyshamim/codeblue/main/install.sh | sh
```

x86_64 and ARM64 (Raspberry Pi 4/5, cloud ARM), glibc 2.35 or newer. The
installer checks the SHA-256 checksum. Or build it: `cargo build --release`.

## Email alerts in two minutes

```sh
codeblue init        # asks for your email and limits
codeblue test-mail   # did it arrive?
codeblue install     # runs in the background, also after a restart
```

Gmail needs an [app password](https://myaccount.google.com/apppasswords), not
your normal one. Any other SMTP server works too. Alerts and reports come as
clean HTML emails with colors and bars, plus a plain text version.

As root (for `[[command]]` checks that need root), copy the program to a root
folder first: `sudo install -m755 ~/.local/bin/codeblue /usr/local/bin/`, then
`sudo codeblue init` and `sudo codeblue install`. Settings go to `/etc/codeblue`.
This service is separate from the one of your user: also use `sudo` for `status`,
`mute` and `report`.

An alert looks like this:

```
Subject: [CRITICAL] web-1: CPU 96.0%

web-1

CRITICAL: CPU 96.0%
  for 5m, limit 90.0%, 4 cores (2026-12-22 14:02)

Most CPU
  Process  CPU    Memory     ID
  ffmpeg   71.0%  412.0 MiB  1822
  ...
```

## Commands

| Command | What it does |
|---|---|
| `codeblue` | live view |
| `codeblue check` | check once; `--json` for scripts |
| `codeblue config` | create or check `~/.config/codeblue/config.toml` |
| `codeblue init`, `test-mail` | set up and test email |
| `codeblue install`, `uninstall` | background service on / off |
| `codeblue run` | the same in this terminal |
| `codeblue status` | is it running? open alerts, email problems |
| `codeblue mute 2h`, `unmute` | no emails while you work on the server |
| `codeblue report` | send a report now; `--print` (text) or `--html` only show it |

Exit codes of `check`: 0 ok, 1 warning, 2 critical, 3 unknown or codeblue failed.

Keys in the live view: `c`/`m` sort by CPU/memory, `p` pause, `+`/`-` speed, `t`
theme, `?` help, `q` quit. On the bars, `│` is your warning limit and `┃` your
critical limit.

## Settings

You only write the lines you change. After a change run `codeblue install` again.

```toml
[cpu]
critical = 95
for = "10m"            # must last this long before an email

[disk]
paths = ["/", "/home"]

[services]
names = ["nginx", "postgresql"]

[[url]]                # the website and its SSL certificate
address = "https://example.com/"

[[tcp]]
address = "10.0.0.5:5432"

[[command]]            # exit code 0 = ok, 1 = warning, 2 = critical
name = "backup"
run = ["/usr/local/bin/check-backup"]

[alerts]
send_warnings = true
quiet = "23:00-07:00"  # critical emails still come

[report]
schedule = "weekly"    # off | daily | weekly

[theme]
preset = "nord"        # codeblue | riff | nord | gruvbox | mono | terminal
accent = "#ff8800"
```

All settings with their defaults: [`src/config/default.toml`](src/config/default.toml).

## What is measured

| Check | Meaning |
|---|---|
| CPU | busy time of all cores together; waiting for a disk does not count |
| Memory, Swap | used; the disk cache counts as free |
| Load | 5 minute load average divided by the cores; about 1.0 = fully busy |
| Disk | used space or used inodes, whichever is higher |
| Disk full | days left at the current growth (background service, after one day) |
| CPU heat | hottest CPU sensor (off by default) |
| Services | is the systemd service active? |
| Websites | expected status code in time, after redirects; days until the certificate ends |
| Ports | does something answer? |
| Your scripts | exit code and first line of output |
| Events | server restarted; Linux ended a program because memory was full |

A check that cannot be read is "unknown", never "ok".

## What it is not

codeblue watches **one server from the inside** and stores no long history. For
graphs over months or many servers in one page, use Netdata, Beszel or
Prometheus. A server that is off cannot send email: set `[heartbeat]` to a free
service like healthchecks.io for that.

## Learn the code

Full documentation: [the wiki](https://github.com/rafeyshamim/codeblue/wiki).
[`docs/GUIDE.md`](docs/GUIDE.md) explains every file (in Hinglish).
More from me: [riff](https://github.com/rafeyshamim/riff), Apple Music in the
Linux terminal. Safety: [`SECURITY.md`](SECURITY.md). License: [MIT](LICENSE).
