# Fastscreen: plán první verze

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Program pro Windows, který po stisku klávesy nechá vybrat oblast a uloží z ní screenshot nebo nahraje video se zvukem.

**Architecture:** Jeden proces s jednou hlavní smyčkou zpráv Win32 (ikona, zkratka, okna) a s vlákny jen pro nahrávání. Výpočty jsou čisté moduly bez volání Windows a mají testy. Obraz jde z `windows-capture` přes ořez na grafické kartě (D3D11 Video Processor → NV12) do Media Foundation Sink Writeru; zvuk z WASAPI přes vlastní míchání do stejného souboru.

**Tech Stack:** Rust 2024, `windows` 0.62 (Win32, D3D11, Direct2D, DirectWrite, Media Foundation), `windows-capture` 2.0, `wasapi` 0.28, `serde` + `toml`, `png`, `jpeg-encoder`, `thiserror`.

**Spec:** `docs/superpowers/specs/2026-12-23-fastscreen-design.md`

## Global Constraints

- Windows 10 od verze 2004 a Windows 11, jen `x86_64-pc-windows-msvc`.
- `windows` zůstává na 0.62.x, stejně jako ve `windows-capture` a `wasapi`; jinak nejdou předávat typy D3D11.
- Bez FFmpeg. Jeden `.exe`, statické CRT (`-C target-feature=+crt-static`), nic dalšího se neinstaluje.
- Všechny souřadnice jsou skutečné pixely virtuální plochy; proces je Per-Monitor-V2 DPI aware.
- Časy médií jsou `i64` v jednotkách 100 ns. Zvuk je 48 000 Hz, stereo.
- Žádný text rozhraní není v kódu; vše jde přes `i18n::t`.
- Každé vlastní okno viditelné při nahrávání má `WDA_EXCLUDEFROMCAPTURE`.
- Volitelná nastavení `windows-capture` se použijí jen po kladném `is_*_supported()`, jinak `Default`.
- Commity jen lokálně na větvi `feat/first-version`. Push až na výslovný pokyn uživatele.
- Zápisy do `HKCU` a `%APPDATA%` ověřuje program spuštěný mimo aplikaci Claude (z terminálu uživatele); uvnitř ní je vidět jen její soukromá kopie.

## Review Focus

1. **Obraz se celou dobu nezmění** (prezentace, čtení): video má plnou délku, ne nulovou. → Úkol 5
2. **Stop během pauzy:** soubor se dokončí a končí okamžikem pauzy. → Úkoly 3 a 5
3. **Klik bez tažení nebo miniaturní výběr:** nic se neuloží, nahrávání pod 64 × 64 px je neaktivní. → Úkoly 2 a 7
4. **Ručně upravené nastavení s nesmyslnou hodnotou** (kvalita 500, fps 7): použije se platná hodnota a ostatní volby zůstanou. → Úkol 2
5. **Schránku drží jiný program:** několik pokusů, pak oznámení; uložený soubor zůstane. → Úkol 7

## Soubory

| Soubor | Odpovědnost |
|---|---|
| `src/main.rs`, `src/lib.rs` | Spuštění, parametry; moduly |
| `src/geometry.rs`, `src/naming.rs`, `src/settings.rs` | Obdélníky a výběr; názvy souborů; uložené volby |
| `src/i18n.rs`, `locales/{cs,sk,en,de,pl,es}.toml` | Texty |
| `src/timeline.rs`, `src/mixer.rs` | Čas s pauzou a rytmus snímků; míchání zvuku |
| `src/recorder/{mod,video,audio,encoder}.rs` | Nahrávání, ořez, zachytávání zvuku, zápis MP4 |
| `src/ui/{theme,widgets,window}.rs` | Barvy, ovládací prvky v Direct2D, základ okna |
| `src/{app,tray,hotkey,autostart,log}.rs` | Stavy programu, ikona, zkratka, spouštění s Windows, záznam |
| `src/overlay/{mod,model}.rs`, `src/screenshot.rs`, `src/clipboard.rs` | Výběr oblasti, uložení obrázku, schránka |
| `src/controls.rs`, `src/settings_window.rs`, `src/dialog.rs` | Panel nahrávání, okno Nastavení, dotazy |
| `examples/trial.rs` | Zkouška nahrávání a měření sladění |

---

### Task 1: Zkouška nahrávání

Ověřuje největší riziko dřív, než vznikne zbytek. Je to samostatný příklad, který se do programu nekopíruje; zůstane jako měřicí nástroj.

**Files:**
- Create: `Cargo.toml`, `.cargo/config.toml`, `.gitignore`, `src/lib.rs`, `examples/trial.rs`, `docs/trial-result.md`

**Interfaces:**
- Produces: příkaz `cargo run --release --example trial -- [--seconds N] [--pause-at N] [--pause-for N] [--fps 30|60] <výstup.mp4>` a `trial --verify <soubor.mp4>`

- [ ] **Step 1: Založit projekt** `fastscreen` s verzemi z hlavičky, statickým CRT a prázdným `src/lib.rs`. Run: `cargo build` → projde.
- [ ] **Step 2: Napsat měřicí signál.** Příklad otevře na hlavním monitoru okno 640 × 360, které každé 2 s na 100 ms zbělá a současně přes výchozí výstup pípne (1 kHz, 100 ms).
- [ ] **Step 3: Napsat nahrávání** oblasti 1280 × 720 kolem okna: `windows-capture` → D3D11 Video Processor (výřez, NV12, BT.709) → `IMFSinkWriter` (H.264, hardware povolen) + WASAPI loopback → AAC 192 kb/s. Snímek se posílá v pevném rytmu fps a při nezměněném obrazu se opakuje poslední. Pauza se vynechá.
- [ ] **Step 4: Napsat `--verify`** přes `IMFSourceReader`: vypíše délku, rozměr, počet snímků a pro každé bliknutí rozdíl proti nejbližšímu pípnutí v ms; skončí kódem 1, když je největší rozdíl přes 100 ms nebo se délka liší od očekávané o víc než 200 ms (`--expect-seconds N`).
- [ ] **Step 5: Zjistit limit kodéru.** `trial --probe` zkusí vytvořit Sink Writer pro 1920×1080, 2560×1440, 3840×2160, 4096×2304, 5120×1440 a 5120×2880 a vypíše, co prošlo, s hardwarem i bez něj.
- [ ] **Step 6: Změřit**

  Run: `cargo run --release --example trial -- --seconds 30 --pause-at 8 --pause-for 5 out.mp4` a pak `… --verify out.mp4 --expect-seconds 25`
  Expected: kód 0. Totéž pro 60 fps a jednou pro 240 s se třemi pauzami.
- [ ] **Step 7: Zapsat naměřené hodnoty** a limit kodéru do `docs/trial-result.md`, commit `feat: recording trial`.
- [ ] **Step 8: Zastavit a ukázat výsledek uživateli.** Při neúspěchu se nepokračuje úkolem 5, dokud se nezmění návrh nahrávání.

### Task 2: Výběr, názvy souborů a nastavení

**Files:** Create: `src/geometry.rs`, `src/naming.rs`, `src/settings.rs` (testy uvnitř modulů)

**Interfaces — Produces:**

```rust
pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }
pub fn from_drag(a: (i32, i32), b: (i32, i32)) -> Option<Rect>;      // None pod 8 px v kterémkoli směru
pub fn monitor_containing(r: Rect, monitors: &[Rect]) -> Option<usize>;
pub fn video_size(w: i32, h: i32, max: (u32, u32)) -> (u32, u32);    // poměrně zmenší, sudé dolů
pub fn can_record(r: Rect, monitors: &[Rect]) -> Result<usize, RecordBlock>; // TooSmall | MultipleMonitors
pub fn toolbar_position(sel: Rect, bar: (i32, i32), monitor: Rect) -> (i32, i32);

pub struct LocalTime { pub year: u16, pub month: u16, pub day: u16, pub hour: u16, pub minute: u16, pub second: u16 }
pub fn free_path(dir: &Path, t: LocalTime, ext: &str) -> PathBuf;

pub enum Quality { Small, High }            pub enum ImageFormat { Png, Jpeg }
pub enum ThemeChoice { System, Light, Dark }
pub struct RecordOptions { pub quality: Quality, pub fps: u32, pub system_audio: bool, pub microphone: Option<String>, pub cursor: bool, pub countdown: u32 }
pub struct Hotkey { pub modifiers: u32, pub vk: u32 }
pub struct Settings { pub language: Option<String>, pub theme: ThemeChoice, pub hotkey: Hotkey, pub image_format: ImageFormat, pub jpeg_quality: u8, pub image_dir: Option<PathBuf>, pub video_dir: Option<PathBuf>, pub record: RecordOptions, pub first_run_done: bool }
pub fn load(path: &Path) -> Settings;  pub fn save(path: &Path, s: &Settings) -> io::Result<()>;
```

`None` u složky znamená výchozí `Obrázky\Fastscreen` / `Videa\Fastscreen` a u jazyka jazyk Windows. `microphone` je ID zařízení.

- [ ] **Step 1: Napsat padající testy**

```rust
assert_eq!(from_drag((100, 80), (20, 30)), Some(Rect { x: 20, y: 30, w: 80, h: 50 }));
assert_eq!(from_drag((10, 10), (12, 300)), None);
let mons = [Rect { x: 0, y: 0, w: 1920, h: 1080 }, Rect { x: -2560, y: 0, w: 2560, h: 1440 }];
assert_eq!(monitor_containing(Rect { x: -500, y: 10, w: 400, h: 300 }, &mons), Some(1));
assert_eq!(can_record(Rect { x: -50, y: 0, w: 100, h: 100 }, &mons), Err(RecordBlock::MultipleMonitors));
assert_eq!(can_record(Rect { x: 0, y: 0, w: 63, h: 100 }, &mons), Err(RecordBlock::TooSmall));
assert_eq!(can_record(Rect { x: 0, y: 0, w: 64, h: 64 }, &mons), Ok(0));
assert_eq!(video_size(1281, 721, (4096, 2304)), (1280, 720));
assert_eq!(video_size(5120, 1440, (4096, 2304)), (4096, 1152));
// lišta 300×40: pod výběrem; u spodního okraje nad ním; přes celý monitor uvnitř
// free_path: "Fastscreen_2026-12-23_14-05-33.png", při shodě "…_2.png", pak "…_3.png"
// nastavení: chybějící soubor → výchozí (PrtSc, PNG, 90, Small, 30, zvuk ano, mikrofon ne, kurzor ano, odpočet 0)
// jpeg_quality=500 → 100, 0 → 1; fps=7 → 30; countdown=9 → 0; theme neporušen
// neplatný TOML → výchozí a původní soubor přejmenován na settings.toml.bad
// save → load vrátí stejné hodnoty; zápis přes dočasný soubor a přejmenování
```

- [ ] **Step 2:** Run `cargo test` → FAIL, chybí funkce.
- [ ] **Step 3: Implementovat.** Neznámá hodnota jednoho pole nesmí zahodit ostatní, proto se pole čtou jednotlivě z `toml::Table`.
- [ ] **Step 4:** Run `cargo test` → PASS. Commit `feat: geometry, naming and settings`.

### Task 3: Čas s pauzou a míchání zvuku

**Files:** Create: `src/timeline.rs`, `src/mixer.rs`

**Interfaces — Produces:**

```rust
impl Timeline { pub fn new(start: i64) -> Self; pub fn pause(&mut self, now: i64); pub fn resume(&mut self, now: i64);
  pub fn media_time(&self, now: i64) -> Option<i64>;   // None v pauze
  pub fn elapsed(&self, now: i64) -> i64; }            // v pauze stojí
impl FramePacer { pub fn new(fps: u32) -> Self; pub fn due(&mut self, media_time: i64) -> Option<i64>; } // čas snímku, nejvýš jednou na snímek
impl Mixer { pub fn new(sources: usize) -> Self; pub fn push(&mut self, source: usize, at: i64, stereo: &[f32]); pub fn drain(&mut self, until: i64) -> Vec<i16>; }
```

- [ ] **Step 1: Napsat padající testy** (`S = 10_000_000`)

```rust
let mut t = Timeline::new(1000 * S);
t.pause(1008 * S); assert_eq!(t.media_time(1010 * S), None); assert_eq!(t.elapsed(1010 * S), 8 * S);
t.pause(1011 * S); t.resume(1013 * S); t.resume(1014 * S);
assert_eq!(t.media_time(1020 * S), Some(15 * S));
// FramePacer(30): 1 s volání po 1 ms → přesně 30 snímků; po výpadku 500 ms jeden snímek se správným časem, ne dávka
// Mixer: drain(1 s) bez dat → 96 000 nul; druhé drain(1 s) → prázdné
// dva zdroje 0.25 + 0.5 → 0.75; 0.8 + 0.8 → i16::MAX, bez přetečení
// blok posunutý o 5 ms proti očekávání naváže bez mezery; posunutý o 50 ms se umístí podle času a mezera je ticho
// data starší než už vydaný čas se oříznou
```

- [ ] **Step 2:** `cargo test` → FAIL. **Step 3:** Implementovat; hranice pro navázání bloku je 10 ms. **Step 4:** `cargo test` → PASS.
- [ ] **Step 5:** Commit `feat: recording timeline and audio mixer`.

### Task 4: Jazyky

**Files:** Create: `src/i18n.rs`, `locales/*.toml` (šest souborů)

**Interfaces — Produces:** `pub enum Lang { Cs, Sk, En, De, Pl, Es }`, `Lang::from_locale(&str) -> Lang`, `Lang::native_name() -> &str`, `set(Lang)`, `t(key: &str) -> &'static str`, `tf(key: &str, args: &[(&str, &str)]) -> String` pro zástupky `{name}`.

- [ ] **Step 1: Napsat padající testy:** `cs-CZ`→Cs, `de-AT`→De, `pt-BR`→En; všechny soubory mají stejné klíče, neprázdné hodnoty a stejné zástupky jako `en.toml`; neznámý klíč vrátí sám sebe.
- [ ] **Step 2:** `cargo test` → FAIL. **Step 3:** Implementovat s `include_str!` a napsat texty pro vše ze spec: nabídka, lišta, panel, okno Nastavení, oznámení a chyby. **Step 4:** `cargo test` → PASS.
- [ ] **Step 5:** Commit `feat: translations`. Další úkoly přidávají nové klíče vždy do všech šesti souborů.

### Task 5: Nahrávání

**Files:** Create: `src/recorder/mod.rs`, `encoder.rs`, `video.rs`, `audio.rs`; Test: `tests/recording.rs`

**Interfaces:**
- Consumes: `Rect`, `video_size`, `RecordOptions`, `Timeline`, `FramePacer`, `Mixer`, naměřený limit z úkolu 1
- Produces:

```rust
pub struct RecordRequest { pub region: Rect, pub monitor: isize /* HMONITOR */, pub options: RecordOptions, pub path: PathBuf }
pub enum AudioSource { System, Microphone }
pub enum RecorderEvent { AudioLost(AudioSource), Finished(PathBuf), Failed { saved: Option<PathBuf>, reason: String } }
impl Recorder { pub fn start(r: RecordRequest, on_event: impl Fn(RecorderEvent) + Send + 'static) -> Result<Recorder, RecordError>;
  pub fn pause(&self); pub fn resume(&self); pub fn is_paused(&self) -> bool; pub fn elapsed(&self) -> Duration;
  pub fn stop(self); pub fn discard(self); }         // stop končí událostí, discard smaže soubor
pub fn microphones() -> Vec<(String /* id */, String /* název */)>;
pub const MAX_VIDEO: (u32, u32);                      // z docs/trial-result.md
```

- [ ] **Step 1: Napsat testy** v `tests/recording.rs`, označené `#[ignore]`, protože potřebují obrazovku; výsledek čtou přes `IMFSourceReader`:
  - `static_screen_has_full_length`: 3 s, nehybný obraz → délka 3,0 ± 0,2 s
  - `stop_while_paused`: 2 s, pauza, 2 s, stop → 2,0 ± 0,2 s
  - `odd_region_is_even`: 641 × 361 → 640 × 360
  - `discard_removes_file`: soubor neexistuje
  - `missing_microphone_records_silence`: ID `"neexistuje"` → `AudioLost(Microphone)` a platný soubor
  - `no_audio_has_no_audio_track`: vypnuté oba zdroje → jen obraz
- [ ] **Step 2:** `cargo test --test recording -- --ignored --test-threads=1` → FAIL.
- [ ] **Step 3: `encoder.rs`:** Sink Writer s D3D správcem, vstup NV12 a PCM 16 bit; když hardware selže, jednou zkusit softwarový kodér. Počáteční datový tok: Vysoká `w*h*fps*0.15`, Malý soubor `w*h*fps*0.05` b/s, nejméně 1 Mb/s. Zvuk AAC 192 / 128 kb/s.
- [ ] **Step 4: `video.rs`:** `on_frame_arrived` jen zkopíruje výřez do vlastní textury; samostatné vlákno podle `FramePacer` převádí poslední snímek a zapisuje. Když kodér nestíhá, snímky se vynechávají, nehromadí. První snímek se čeká před spuštěním času.
- [ ] **Step 5: `audio.rs`:** WASAPI sdílený režim s automatickým převodem na 48 kHz stereo f32, čas bloku z QPC. Při ztrátě zařízení poslat `AudioLost` jednou a pokračovat tichem. Zvuk se zapisuje se zpožděním 200 ms, aby dorazily oba zdroje.
- [ ] **Step 6: `mod.rs`:** spojit; chyba zápisu nebo zavření zdroje ukončí nahrávání, pokusí se soubor dokončit a pošle `Failed`, případně `Finished` při odpojení monitoru.
- [ ] **Step 7:** Testy → PASS. Text 9 pt při 100 % čitelný v obou kvalitách, jinak upravit koeficienty. Commit `feat: screen recorder`.

### Task 6: Program na pozadí a vzhled

**Files:** Create: `src/main.rs`, `src/app.rs`, `src/tray.rs`, `src/hotkey.rs`, `src/log.rs`, `src/ui/{mod,theme,widgets,window}.rs`, `assets/fastscreen.ico`, `build.rs`

**Interfaces — Produces:**

```rust
pub enum State { Idle, Selecting, Countdown, Recording, Finishing }
pub enum Input { Hotkey, TrayClick, SecondInstance, RecordClicked, CountdownDone, Cancel, StopClicked, RecorderDone }
pub enum Action { None, OpenOverlay, CloseOverlay, StartCountdown, StartRecording, StopRecording }
pub fn step(s: State, i: Input, countdown: u32) -> (State, Action);
pub fn notify(title: &str, body: &str, open_on_click: Option<PathBuf>);
pub fn register(h: Hotkey) -> Result<(), HotkeyTaken>;  pub fn hotkey_label(h: Hotkey) -> String;  // "Ctrl+Shift+S"
pub struct Palette { pub background: u32, pub surface: u32, pub text: u32, pub muted: u32, pub accent: u32, pub border: u32, pub danger: u32 }
pub fn palette(choice: ThemeChoice) -> &'static Palette;  pub fn is_dark(choice: ThemeChoice) -> bool;
// widgets: Button, Checkbox, Dropdown, Slider, Tabs, HotkeyField, PathField; společně layout/paint/mouse/key, Tab a Enter fungují
```

- [ ] **Step 1: Napsat padající testy** pro `step`: Idle+Hotkey → Selecting/OpenOverlay; Recording+Hotkey → Finishing/StopRecording; Recording+TrayClick a +SecondInstance → beze změny; Countdown+Cancel → Idle/None; Countdown+Hotkey → Idle/None; Finishing+Hotkey → beze změny; RecordClicked s odpočtem 0 → StartRecording, se 3 → StartCountdown. Dále kontrast textu k pozadí v obou paletách ≥ 4,5 : 1.
- [ ] **Step 2:** `cargo test` → FAIL. **Step 3:** Implementovat `step` a palety → PASS.
- [ ] **Step 4: Okolí:** pojmenovaný mutex a zpráva první instanci (`--background` u druhé nic neotevře); `Shell_NotifyIcon` s oznámeními; `RegisterHotKey`; obnovení ikony po `TaskbarCreated`; záznam do `%LOCALAPPDATA%\Fastscreen\fastscreen.log`, nad 1 MB začne nový.
- [ ] **Step 5: Nabídka** přesně podle spec, včetně podnabídek Jazyk (vlastní názvy jazyků) a Vzhled. Tmavý režim systémové nabídky přes `uxtheme` ordinály 135 a 136, načítané za běhu; když chybí, zůstane světlá a program běží dál. Změna režimu ve Windows (`WM_SETTINGCHANGE`) se projeví hned.
- [ ] **Step 6: Ověřit ručně** nabídku ve světlém i tmavém režimu a druhé spuštění. Commit `feat: tray app shell and theming`.

### Task 7: Výběr oblasti a screenshot

**Files:** Create: `src/overlay/mod.rs`, `src/overlay/model.rs`, `src/screenshot.rs`, `src/clipboard.rs`

**Interfaces:**
- Consumes: `geometry`, `Settings`, `widgets`, `free_path`, `notify`
- Produces:

```rust
pub enum OverlayResult { Save(Rect), Copy(Rect), Record(Rect, usize), Cancelled }
pub fn open(settings: &Settings, on_result: impl FnOnce(OverlayResult, Frozen) + 'static);
pub struct Frozen { pub origin: (i32, i32), pub w: i32, pub h: i32, pub bgra: Vec<u8> }
impl Frozen { pub fn grab() -> Result<Frozen>; pub fn crop(&self, r: Rect) -> Image; }
pub fn write_image(img: &Image, path: &Path, f: ImageFormat, jpeg_quality: u8) -> io::Result<()>;
pub fn copy_image(img: &Image) -> Result<(), ClipboardBusy>;  pub fn copy_file(p: &Path) -> Result<(), ClipboardBusy>;
```

- [ ] **Step 1: Napsat padající testy** modelu: tažení vytvoří výběr; tažení za úchyt mění hranu a může přejít přes protější; posun nevyjede z plochy; klik bez tažení nic nevybere; tažení mimo začne nový. `crop` se záporným počátkem vrátí správné pixely; PNG po načtení odpovídá bajt po bajtu a má neprůhlednou alfu.
- [ ] **Step 2:** `cargo test` → FAIL. **Step 3:** Implementovat model, ořez, PNG a JPEG → PASS.
- [ ] **Step 4: Okno výběru:** jedno okno přes celou virtuální plochu, zmrazený obraz přes `BitBlt`, ztmavení, rozměr, úchyty, lišta v měřítku monitoru a klávesy podle spec. `Record` je neaktivní s vysvětlením podle `RecordBlock`.
- [ ] **Step 5: Schránka:** obrázek jako `CF_DIBV5` i `PNG`, soubor jako `CF_HDROP`. Obsazená schránka: 10 pokusů po 50 ms, pak `ClipboardBusy` a oznámení. Test drží schránku otevřenou z jiného vlákna a čeká `ClipboardBusy`, ne pád.
- [ ] **Step 6:** Nedostupná složka → oznámení a výběr zůstane otevřený.
- [ ] **Step 7: Ověřit ručně** 100 % a 150 %, monitor vlevo od hlavního, a změřit zobrazení do 200 ms (čas zapsat do záznamu). Commit `feat: region selection and screenshots`.

### Task 8: Ovládání videa

**Files:** Create: `src/controls.rs`; Modify: `src/overlay/mod.rs`, `src/app.rs`

**Interfaces — Produces:** `pub fn options_panel(o: &mut RecordOptions, mics: &[(String, String)]) -> Panel` (sdílí ho lišta i okno Nastavení), `Controls::show(region: Rect, monitor: Rect)`, `format_time(Duration) -> String`

- [ ] **Step 1: Test** `format_time`: 42 s → `00:42`, 3 661 s → `1:01:01`. FAIL → implementovat → PASS.
- [ ] **Step 2: Panel ⚙** se šesti volbami ze spec; změna se hned uloží. Když `video_size` oblast zmenší, panel ukáže výsledný rozměr.
- [ ] **Step 3: Během nahrávání:** odpočet, rámeček propouštějící kliknutí a panel s časem, Pauza/Pokračovat, Stop, Zahodit s potvrzením. Panel je mimo oblast, a když není místo, uvnitř. Nebere aktivní okno.
- [ ] **Step 4: Po dokončení** `copy_file`, oznámení a návrat do klidu; `AudioLost` a `Failed` mají vlastní oznámení.
- [ ] **Step 5: Ověřit ručně:** celá obrazovka → v MP4 není rámeček, panel ani odpočet; soubor jde vložit do chatu. Commit `feat: recording controls`.

### Task 9: Okno Nastavení a spouštění s Windows

**Files:** Create: `src/settings_window.rs`, `src/dialog.rs`, `src/autostart.rs`; Modify: `src/app.rs`, `src/tray.rs`

**Interfaces — Produces:** `autostart::{is_enabled() -> bool, set(bool) -> Result<()>, repair_path() -> Result<()>}`, `run_command(exe: &Path) -> String`, `approved(bytes: Option<&[u8]>) -> bool`, `settings_window::open(&Settings, on_ok: impl FnOnce(Settings))`, `dialog::ask(title, text, buttons) -> usize`

- [ ] **Step 1: Napsat padající testy:** `run_command(r"C:\Moje složka\fastscreen.exe")` → `"C:\Moje složka\fastscreen.exe" --background` včetně uvozovek; `approved(None)` → true, `[2,0,…]` → true, `[3,0,…]` → false.
- [ ] **Step 2:** `cargo test` → FAIL. **Step 3:** Implementovat přes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` a `…\Explorer\StartupApproved\Run`, hodnota `Fastscreen` → PASS. `repair_path` nic nevytváří, když položka chybí.
- [ ] **Step 4: Okno** se záložkami Obecné, Klávesové zkratky, Formáty a Video podle spec. Posuvník kvality s číslem je aktivní jen pro JPEG. Obsazená zkratka se ohlásí přímo v okně a původní zůstane platná. OK použije vše bez restartu, Zrušit a `Esc` nic.
- [ ] **Step 5: První spuštění:** jednou dotaz na spouštění s Windows, ne při `--background`. Obsazený PrtSc → dotaz s předvyplněným `Ctrl+Shift+S`.
- [ ] **Step 6: Ověřit ručně** všechny záložky ve světlém i tmavém režimu a ve všech šesti jazycích, že se texty vejdou. Commit `feat: settings window and autostart`.

### Task 10: Odolnost a závěrečné ověření

**Files:** Create: `README.md`, `docs/manual-test.md`; Modify: `src/app.rs`, `src/recorder/mod.rs`

- [ ] **Step 1: Ukončení při nahrávání:** Ukončit z nabídky i odhlášení (`WM_QUERYENDSESSION`, `ShutdownBlockReasonCreate`) nejdřív dokončí soubor. `WM_DISPLAYCHANGE` nahrávání zastaví a uloží.
- [ ] **Step 2: Sepsat `docs/manual-test.md`:** každá položka „Kdy je hotovo“ a „Když se něco pokazí“ ze spec s postupem a kolonkou výsledku.
- [ ] **Step 3: Sestavit:** `cargo test && cargo clippy -- -D warnings && cargo build --release` → bez chyb. `dumpbin /dependents target\release\fastscreen.exe` neobsahuje `VCRUNTIME`.
- [ ] **Step 4: Projít seznam** a zapsat skutečné výsledky, včetně čtyřminutového videa (`trial --verify`), paměti v klidu do 30 MB a přehrání v prohlížeči. Co nejde ověřit (Windows 10, odhlášení), označit jako neověřené.
- [ ] **Step 5: README** česky a anglicky: co program umí, zkratky, sestavení, známá omezení. Commit `docs: readme and test results`.

### Task 11: Vydávání verzí

**Files:** Create: `CHANGELOG.md`, `.github/workflows/release.yml`

- [ ] **Step 1: `CHANGELOG.md`** česky, oddíl `## 0.1.0` se seznamem funkcí a známých omezení.
- [ ] **Step 2: Workflow** při značce `v*`: ověří, že značka odpovídá verzi v `Cargo.toml`, spustí testy, sestaví `fastscreen.exe`, z changelogu vezme oddíl verze (prázdný = chyba) a vytvoří release s `.exe` a jeho SHA-256.
- [ ] **Step 3: Ověřit** výběr oddílu a kontrolu verze místně, stejnými příkazy jako ve workflow. Samotný release jde ověřit až po pushi, který schvaluje uživatel.
- [ ] **Step 4:** Commit `ci: publish releases from tags`.
