# codeblue ka code samjho

Ye guide batati hai ki kaunsi file kya karti hai aur kyun. Har file ke upar bhi
ek chhota comment hai.

## 1. Poora flow

```
Linux ki files (/proc, /sys)
        │  checks/   padhta hai aur number nikalta hai
        ▼
     Reading   (naam, value, level: ok / warning / critical)
        ├──▶ output/  `codeblue check` ka table ya JSON
        ├──▶ ui/      `codeblue` ka live view
        └──▶ alerts/  email bhejna hai ya nahi? ──▶ email/  bhejo
                 ▲
                 └── service/run.rs  ye sab har 30 second mein chalata hai
```

Sab ek hi `Reading` use karte hain. Isliye live view aur `check` kabhi alag
jawab nahi denge.

**`/proc` kya hai?** Ye asli files nahi hain. Linux yahan apni jaankari text ki
tarah dikhata hai. Khud dekho: `cat /proc/loadavg`, `head -3 /proc/meminfo`.

## 2. Files

| File | Kaam |
|---|---|
| `src/main.rs` | command line padhna aur sahi function chalana |
| `src/config/default.toml` | saari settings aur unki default values |
| `src/config/mod.rs` | aapki file ko default ke upar rakhna, galti pakadna |
| `src/config/theme.rs` | rang aur themes |
| `src/checks/mod.rs` | `Level`, `Reading`, aur saare checks chalana |
| `src/checks/cpu.rs` | CPU kitna busy hai |
| `src/checks/memory.rs` | RAM aur swap |
| `src/checks/load.rs` | load average |
| `src/checks/disk.rs` | disk ki jagah aur inodes |
| `src/checks/temperature.rs` | CPU ka temperature |
| `src/checks/network.rs` | download / upload speed |
| `src/checks/processes.rs` | chal rahe programs |
| `src/checks/slow.rs` | jo checks intezaar karte hain, unhe ek saath chalana |
| `src/checks/services.rs` | systemd services chal rahi hain? |
| `src/checks/url.rs` | website jawab de rahi hai? |
| `src/checks/certificate.rs` | SSL certificate kitne din aur chalega |
| `src/checks/tcp.rs` | port khula hai? |
| `src/checks/command.rs` | aapki apni script chalana |
| `src/config/span.rs` | `"5m"` aur `"23:00-07:00"` padhna |
| `src/alerts/rules.rs` | **sabse zaroori:** kab email jaani chahiye |
| `src/alerts/trend.rs` | disk kitne din mein bharegi |
| `src/alerts/system.rs` | restart hua? RAM bharne se program band hua? |
| `src/alerts/mute.rs` | `codeblue mute 2h` |
| `src/alerts/state.rs` | restart ke baad bhi yaad rakhna (`state.json`) |
| `src/email/message.rs` | email mein kya likha hoga |
| `src/email/outbox.rs` | jo email abhi nahi gayi, use baad mein bhejna |
| `src/email/smtp.rs` | email sach mein bhejna |
| `src/service/run.rs` | background ka main loop |
| `src/service/systemd.rs` | `install` / `uninstall` |
| `src/service/report.rs` | roz / hafte ki report ka hisaab |
| `src/service/status.rs` | `codeblue status` |
| `src/setup.rs` | `codeblue init` ke sawaal |
| `src/output/format.rs` | `1536` ko `1.5 KiB` banana, jaise chhote kaam |
| `src/output/table.rs` | `check` ka rangeen table |
| `src/ui/mod.rs` | live view ka main loop |
| `src/ui/sampler.rs` | background thread jo checks chalata hai |
| `src/ui/app.rs` | kya dikh raha hai, aur har key kya badalti hai |
| `src/ui/draw.rs` | screen par draw karna |
| `src/ui/history.rs` | chhote graph ke liye purani values |

**Padhne ka order:** `main.rs` → `checks/mod.rs` → `checks/load.rs` (sabse
chhota) → `checks/cpu.rs` → `config/mod.rs` → `ui/mod.rs` → `ui/app.rs` →
`ui/draw.rs`.

## 3. Mushkil hisse

**CPU % kaise nikalta hai?** `/proc/stat` sirf "boot se ab tak kitna time" batata
hai. Isliye do baar padhte hain aur farak dekhte hain:

```
pehle:  total 100, khaali 70
baad:   total 200, khaali 120
farak:  total 100, khaali 50   →  50% busy
```

`Cpu` struct pichhla number yaad rakhta hai. Isliye sirf pehli baar 0.5 second
rukna padta hai.

**Level kaise tay hota hai?** `Limits::level()`: value `critical` ke barabar ya
upar hai toh Critical, `warning` ke barabar ya upar hai toh Warning. Padh nahi
paaye toh `Unknown`, kabhi `Ok` nahi: kharab check ko "sab theek" bolna sabse
khatarnak galti hoti.

**Settings overlay:** pehle `default.toml` padhte hain, phir aapki file ki values
uske upar rakhte hain (`overlay` function). Isliye aapko sirf badli hui lines
likhni hain.

**Live view mein 3 threads:**

```
keyboard thread ──┐
                  ├──▶ channel ──▶ main thread (App badlo, draw karo)
sampler thread ───┘
```

- *Thread*: ek hi program ke andar saath-saath chalne wala kaam.
- *Channel*: threads ke beech ka pipe. Ek taraf se message daalo, doosri taraf nikalo.
- Main thread tab tak sota hai jab tak message na aaye, isliye CPU bachta hai.
- Koi check atak jaye (jaise band padi network disk), tab bhi `q` kaam karega.

**Email kab jaati hai?** `rules.rs` har check ke liye ye karta hai:

```
theek ──kharab──▶ pending ──`for` jitni der kharab──▶ alert khula (1 email)
  ▲                  │                                     │
  └──theek ho gaya───┘      limit se 5% neeche aaya ───────┘ (1 email: OK)
```

- `for` na ho toh har 2 second ke spike par email aati.
- 5% margin (`recover_margin`) na ho toh 89, 91, 89, 91 par baar-baar email aati.
- `state.json` na ho toh program restart hote hi wahi email dobara aati.
- Function ko time bahar se milta hai (`Now`), isliye test 48 ghante ek pal mein
  chala leta hai.

**Internet band ho toh?** Email `outbox` mein rukti hai: 1, 5, 15, phir har 30
minute mein dobara koshish. Net aane par sab ek hi email mein jaati hain.

**SSL certificate kya hai?** Website ka pehchaan-patra, jiski expiry date hoti
hai. Expire hua toh browser sabko laal warning dikhata hai. Isliye 14 din pehle
warning aur 5 din pehle critical dikhta hai. Email default mein sirf critical par
jaati hai (`send_warnings = true` se warning par bhi). **nginx** ek web server hai: browser ko website ki files wahi deta hai.

**Email ka HTML:** `email/message.rs` har email do roop mein banata hai: saada
text aur HTML. Mail programs `<style>` aur naye CSS hata dete hain, isliye HTML
sirf tables aur `style="..."` se bana hai. Bar bhi do table cells hain (ek
rangeen, ek grey). Dekhna ho toh: `codeblue report --html > r.html`, phir browser
mein kholo. Har naam `escape()` se guzarta hai, taaki process ka naam `<b>` jaisa
ho toh bhi wo text hi rahe, HTML na bane.

**Root ke liye alag niyam:** root service jo program chalati hai, agar wo aapke
user ki file ho, toh aapke user mein chalne wala koi bhi virus usko badal kar root
ban sakta hai. Isliye `install` (as root) check karta hai ki program aur settings
sirf root ki hon (`only_root`). Root ki settings `/etc/codeblue` mein, state
`/var/lib/codeblue` mein.

**Heartbeat kyun?** Server hi band ho gaya toh wo khud email nahi bhej sakta.
Isliye codeblue har round ke baad ek address kholta hai. healthchecks.io dekhta
hai ki ye aana band hua, aur wo aapko email karta hai.

**`unsafe` kahan hai?** Jahan seedhe C ke functions bulate hain: `disk.rs`,
`processes.rs`, `format.rs` (local time), `report.rs`, `command.rs` (program band
karna), `config/mod.rs` (root hai?), `setup.rs` (password chhupana). Rust unhe check nahi kar sakta,
isliye har jagah `SAFETY` comment batata hai ki ye theek kyun hai.

## 4. Rust ke words jo yahan dikhenge

| Word | Matlab | Kahan dekho |
|---|---|---|
| `Result` / `?` | kaam hua ya error; `?` error ko upar bhej deta hai | har `measure()` |
| `Option` | value hai (`Some`) ya nahi (`None`) | `Reading.value` |
| `enum` | in mein se koi ek | `Level` |
| `match` | har case ka alag jawab | `Limits` / `word()` |
| `#[derive(...)]` | Rust khud code likh deta hai (print, compare, JSON) | `Reading` |
| `&` | udhaar lena, malik nahi banna | `draw(frame, app: &App)` |
| `&mut` | udhaar lekar badalna | `Checker::run(&mut self)` |

## 5. Khud badlo

**Naya check jodo:**
1. `src/checks/mera.rs` banao, `pub fn measure() -> Measured` ke saath. Ye
   `Ok((value, "detail".into()))` dega.
2. `src/checks/mod.rs` mein `mod mera;` aur `Checker::fast` mein ek `reading(...)` line.
   Agar check ko intezaar karna padta hai (network), toh `slow.rs` ke `run` mein.
3. `default.toml` mein limits, aur `config/mod.rs` ke `Config` mein field aur
   `validate` mein ek line.

Table, JSON, live view, email aur report mein wo apne aap dikhega. Code likhe
bina bhi check jod sakte ho: settings mein `[[command]]`.

**Naya theme jodo:** `src/config/theme.rs` ke `PRESETS` mein ek line. Order:
accent, ok, warning, critical, dim.

**Nayi key jodo:** `src/ui/app.rs` ka `on_key`, aur `src/ui/draw.rs` ka `HELP`.

## 6. Badalne ke baad

```sh
cargo fmt      # code saaf karo
cargo clippy   # galtiyon ke sujhav
cargo test     # sab tests
cargo run      # chala kar dekho
cargo run -- check --json
```

Tests har file ke neeche `mod tests` mein hain. Wo ye bhi dikhate hain ki
function ko kaise use karna hai. `tests/cli.rs` poora program chalata hai (khaali
home folder aur nakli `systemctl` ke saath), `tests/installer.rs` `install.sh` ko.
