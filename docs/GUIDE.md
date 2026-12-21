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
        └──▶ ui/      `codeblue` ka live view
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

**`unsafe` kahan hai?** `disk.rs` aur `processes.rs` mein, kyunki wahan seedhe C
ke functions (`statvfs`, `sysconf`) bulate hain. Rust unhe check nahi kar sakta,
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
2. `src/checks/mod.rs` mein `mod mera;` aur `Checker::run` mein ek `reading(...)` line.
3. `default.toml` mein limits, aur `config/mod.rs` ke `Config` mein field aur
   `validate` mein ek line.

Table, JSON aur live view mein wo apne aap dikhega.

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
function ko kaise use karna hai.
