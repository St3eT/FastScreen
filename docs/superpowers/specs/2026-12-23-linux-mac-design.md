# FastScreen pro Linux a Mac: návrh

Stav k 23. 12. 2026: kroky 1 až 4 jsou hotové a Linux vyšel jako Preview ve verzi 1.2.0. Kroky 5 a 6 (Mac) jsou napsané a zkouší se na počítačích GitHubu, nevydané.

Ve skutečnosti jinak než v návrhu níže:

- Linux se vydává jako `FastScreen-linux-x86_64.tar.gz`, ne jako AppImage, a na novou verzi jen upozorní.
- Virtuální stroj se nepoužil. Linux se zkoušel jen automaticky na virtuální obrazovce GitHubu, Wayland vůbec ne.
- Na Linuxu s X11 rámeček a panel při nahrávání jsou.
- `src/platform/unsupported.rs` už není, nahradily ho skutečné části pro Linux a Mac.

## Cíl

Stejný FastScreen na Linuxu a Macu: vybrat oblast, uložit nebo zkopírovat screenshot, kreslit do něj, nahrát video se zvukem. Jeden repozitář, jeden popis změn, stejný vzhled a stejné jazyky.

Verze pro Windows se nesmí zhoršit: zůstane jeden malý `.exe` bez dalších knihoven a se stejnými funkcemi.

**Mimo rozsah:** obchody s aplikacemi, starší systémy, nové funkce jen pro jeden systém.

## Z čeho vycházíme

- Z asi 7 400 řádků kódu je zhruba 40 % na Windows nezávislých, nebo skoro nezávislých: výběr, kreslení, ovládací prvky, nastavení, překlady, stavy programu, míchání zvuku a časová osa videa.
- Windows potřebuje snímání, kódování, zvuk, okna, vykreslování, ikona u hodin, zkratka, schránka, spouštění se systémem, instalace a aktualizace.
- Mac k dispozici není a macOS se smí virtualizovat jen na počítačích Apple.
- **Linux vyzkoušet jde.** Na Windows 11 Pro ho lze spustit zdarma ve virtuálním stroji (Hyper-V). Neověří to všechny grafické karty, ale výběr, povolení, zvuk, zkratky i nahrávání ano.
- GitHub umí veřejnému repozitáři zdarma sestavovat a testovat na Windows, Linuxu i Macu.

## Možné postupy

| | Co by to znamenalo | Proč ano / ne |
|---|---|---|
| **A. Společné jádro, zvláštní část pro každý systém** | Logika a vzhled jsou společné, každý systém má vlastní snímání, okna a kódování. | **Doporučeno.** Windows zůstane malý a rychlý. Nejvíc práce s okny. |
| B. Přepsat na hotové rozhraní (Tauri, Qt) | Okna by řešila cizí knihovna. | Větší program, přepisování fungující verze pro Windows. Výběr přes celou obrazovku a snímání by se stejně psaly zvlášť. |
| C. Tři samostatné programy | Každý ve svém jazyce. | Každá oprava třikrát, verze by se rozešly. |

## Stavba (postup A)

- `src/platform/windows`, `linux` a `macos` nabízejí zbytku programu stejné funkce: monitory, snímek obrazovky, záznam oblasti, okna, ikona, zkratka, schránka, spouštění se systémem, instalace. Při sestavení se použije jen jedna.
- Windows dál kreslí přes Direct2D. Linux a Mac dostanou společné vykreslování v Rustu (`tiny-skia`, text přes `cosmic-text`), aby se neladilo dvakrát.
- Ikony tlačítek jsou dnes z písma Windows, které se jinam šířit nesmí. Nahradí je vlastní, na všech systémech stejné.

## Linux

**Podpora:** Ubuntu 24.04 a novější a aktuální Fedora, prostředí GNOME a KDE. Jiná můžou fungovat, ale bez záruky.

- **Snímání:** přes systémové portály, které fungují na Waylandu. Systém se napoprvé zeptá na povolení. U videa může program požádat o jeho zapamatování; jestli ho systém nabídne, záleží na prostředí.
- **Video:** obraz a zvuk z PipeWire, kódování přes GStreamer. Některé distribuce H.264 v základu nemají. Program to pozná a napíše, co doinstalovat.
- **Zkratka:** GNOME od verze 48 a KDE umí zkratky programů, uživatel je potvrdí v systémovém okně. Jinde se v nastavení systému přiřadí příkaz `fastscreen --select`.
- **Soubor:** jeden `AppImage`, který se umí sám aktualizovat jako `.exe`.

**Co bude jinak než na Windows:**
- Na Waylandu si program nemůže sám umístit okno ani ho vyjmout ze záznamu. Rámeček a panel při nahrávání proto nebudou. Zastaví se zkratkou nebo z ikony.
- GNOME v základu nemá ikony u hodin (Ubuntu je přidává). Bez nich se program ovládá zkratkou a opětovným spuštěním.
- Výběr nepůjde táhnout přes více monitorů.

## Mac

**Podpora:** macOS 15 a novější, procesory Apple i Intel.

- **Snímání:** ScreenCaptureKit umí oblast, zvuk počítače i mikrofon a dovolí vynechat vlastní okna. Rámeček a panel tedy zůstanou jako na Windows.
- **Video:** kodér v macOS, bez FFmpegu.
- **Zkratka:** ⌘⇧2, protože Mac nemá PrtSc a ⌘⇧3 až 5 používá systém. Jde změnit.
- **Povolení:** uživatel musí povolit nahrávání obrazovky, u mikrofonu i ten. Program ho k tomu navede.
- **Soubor:** aplikace v `.zip`, přetáhne se do Aplikací.

**Podepisování:** bez účtu Apple za 99 dolarů ročně bude macOS před programem varovat a první spuštění se musí povolit v Nastavení systému. Program ale musí mít aspoň *stálý* podpis. Jinak macOS po každé aktualizaci zapomene povolení nahrávat obrazovku. Podle dokumentace Apple na to stačí vlastní bezplatný certifikát, uložený v tajných údajích repozitáře. Nesmí se ztratit ani vyměnit. Na skutečném Macu to ověřené nemáme.

## Vydávání

- Jeden release se třemi soubory: `FastScreen.exe`, `FastScreen-linux.AppImage`, `FastScreen-macos.zip`. Dnešní aktualizace na Windows hledá přesně `FastScreen.exe`, takže ji nové soubory nerozbijí.
- Když se sestavení pro Linux nebo Mac nepovede, verze pro Windows vyjde i tak.
- Nevyzkoušený systém bude v releasu, v README i v programu označený **Preview, not tested on real hardware** a poprosí o hlášení chyb. Označení zmizí, až ho někdo na skutečném počítači projde podle `docs/manual-test.md`.

## Postup

| Krok | Výsledek | Jak se ověří |
|---|---|---|
| 1. Oddělit společnou část | Windows funguje přesně jako dřív | úplně, tady |
| 2. Společné vykreslování a ikony | stejný vzhled bez Windows | porovnáním obrázků na všech třech systémech |
| 3. Linux: screenshot a kreslení | první použitelná verze | ve virtuálním stroji |
| 4. Linux: video a zvuk | plná verze | ve virtuálním stroji |
| 5. Mac: screenshot a kreslení | zkušební verze | jen sestavení a testy na GitHubu |
| 6. Mac: video a zvuk | zkušební verze | jen sestavení a testy na GitHubu |

**Krok 1 je hotový.** Mimo `src/platform/windows` už program Windows nezmiňuje. `src/platform/unsupported.rs` je prázdná náhrada, díky které jde hranici kdykoli ověřit: `cargo clippy --lib --bins --tests --target x86_64-unknown-linux-gnu -- -D warnings` (pro Mac `aarch64-apple-darwin`). Nový systém nabídne stejné moduly a funkce jako ona.

**Krok 2 je hotový na Windows.** `src/render.rs` kreslí bez systému, `src/ui/icons.rs` jsou vlastní ikonky pro všechny systémy. Windows dál kreslí přes Direct2D. `cargo test --lib --features software` a `cargo run --features software` spustí na Windows testy i celý program s novým vykreslováním. Pro Linux a Mac je zatím ověřený jen překlad; porovnání obrázků tam čeká na spuštění na GitHubu. Písmo se bere ze systému, emoji jsou na rozdíl od Direct2D barevné.

Každý krok jde vydat samostatně. **Linux jde první, protože ho můžeme opravdu vyzkoušet.** U Macu je i s testy pravděpodobné, že první verze nebude u někoho fungovat a opravy půjdou podle hlášení.

## Rizika

- **Mac naslepo.** Povolení, více monitorů a zvuk se bez Macu ověřit nedají. Kroky 5 a 6 proto dávají smysl, až bude aspoň jeden člověk ochotný zkoušet.
- **Rozdíly na Linuxu.** Portály se mezi prostředími a verzemi liší, proto je seznam podporovaných krátký.
- **Víc údržby.** Každá nová funkce se bude dělat a zkoušet na třech systémech.

## Co je potřeba rozhodnout

1. Jestli platí pořadí Linux, potom Mac.
2. Jestli se smí na tomto počítači zapnout Hyper-V a vytvořit virtuální stroj s Ubuntu (asi 30 GB místa a restart). Bez něj bude i Linux jen zkušební.

## Zdroje

- [Portál ScreenCast a zapamatování povolení](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html)
- [Zkratky programů v GNOME 48](https://release.gnome.org/48/developers/)
- [Nastavení ScreenCaptureKit](https://developer.apple.com/documentation/screencapturekit/scstreamconfiguration)
- [Ztráta povolení bez stálého podpisu](https://developer.apple.com/forums/thread/795739) a [jak se podpis posuzuje (TN2206)](https://developer.apple.com/library/archive/technotes/tn2206/_index.html)
- [Počítače GitHubu zdarma pro veřejné repozitáře](https://docs.github.com/en/actions/reference/runners/github-hosted-runners)
