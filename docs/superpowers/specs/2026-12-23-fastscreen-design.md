# Fastscreen: návrh první verze

Datum: 23. 12. 2026
Stav: schváleno 23. 12. 2026

Označení: **[zadání]** = řekl to uživatel, **[návrh]** = rozhodnutí autora návrhu, které jde změnit.

## Záměr

Program pro Windows ve stylu Lightshotu, který kromě screenshotů umí i video **[zadání]**. Uživatel vybere oblast a u ní se rozhodne, jestli uloží screenshot, nebo začne nahrávat **[zadání]**. Stejný nástroj má zvládnout rychlé video i „něco víc profi“ a vše se volí přímo při pořizování videa **[zadání]**.

## Cíle

- Od stisku klávesy k uloženému screenshotu nebo běžícímu nahrávání vedou jen výběr oblasti a jedno kliknutí.
- Profi volby jsou po ruce u výběru, ale nezdržují toho, kdo je nepotřebuje.
- Program se umí spouštět s Windows **[zadání]** a na pozadí skoro nic nespotřebuje.
- Jeden soubor `.exe` bez instalace dalších součástí.

## Co v první verzi nebude [návrh]

- Kreslení do screenshotů (šipky, text, rozmazání). Kandidát na druhou verzi.
- GIF, střih videa, nahrávání na web, webkamera.
- Sledování pohybujícího se okna; nahrává se pevná oblast.
- Zvláštní zpracování HDR; na HDR monitoru mohou být barvy nepřesné.
- Instalátor, automatické aktualizace, podpis programu.

## Čemu se vyhnout

- Okno s nastavením, kterým se musí projít před každým nahráváním.
- Vlastní ovládací prvky programu viditelné ve videu nebo screenshotu.
- Tichá ztráta nahrávky: chyba se vždy ohlásí a už uložené soubory se nepřepisují.

## Omezení

- Windows 11 a Windows 10 od verze 2004, jen 64bit **[návrh]**. Na Windows 10 může systém kolem nahrávaného monitoru kreslit žlutý rámeček, který tam nejde vypnout.
- Rust, video kóduje Windows, bez FFmpeg **[zadání]**.
- Oblast videa musí ležet celá na jednom monitoru, protože se snímá po monitorech. Screenshot může být přes více monitorů.
- Rozměry videa musí být sudé; lichý rozměr se zmenší o 1 px.
- Když je oblast větší, než kodér zvládne (často kolem 4096 px na šířku), video se poměrně zmenší a panel voleb to předem ukáže **[návrh]**. Skutečný limit ověří úvodní zkouška.
- Různé monitory mohou mít různé zvětšení; všechny souřadnice se počítají ve skutečných pixelech.

## Zvažované přístupy

1. **Čistý Rust s kodérem z Windows (vybráno uživatelem).** Malý program v jednom souboru a rychlý start. Okna dají víc práce, videoformát je hlavně MP4.
2. **Rust + FFmpeg.** Nejvíc formátů, ale desítky MB navíc a další přibalený program.
3. **C# / .NET.** Nejsnazší tvorba oken, ale větší program nebo závislost na .NET a pomalejší start.

## Chování

### Na pozadí

Program nemá hlavní okno, jen ikonu u hodin. Běží vždy jen jednou; druhé spuštění otevře výběr oblasti v už běžícím programu.

Levý klik na ikonu otevře výběr oblasti. Nabídka pravého kliku:

```
Vybrat oblast            PrtSc
Otevřít složku screenshotů
Otevřít složku videí
Nastavení…
Jazyk                    ▸
Vzhled                   ▸
[✓] Spouštět s Windows
Ukončit
```

Spouštění s Windows je přepínač **[návrh]**, ve výchozím stavu vypnutý; při prvním spuštění se program jednou zeptá, jestli ho zapnout. Používá zápis pro aktuálního uživatele (`HKCU\...\Run`) s parametrem `--background`, takže nepotřebuje práva správce a po přihlášení naběhne potichu. Při každém startu si program ověří, že zapsaná cesta odpovídá jeho umístění, a případně ji opraví. Stav přepínače se čte z registru. Je-li položka vypnutá ve Správci úloh, přepínač to ukáže jako vypnuto; zapnutí v programu ji znovu povolí.

### Okno Nastavení

Okno se záložkami podle Lightshotu **[zadání]**, obsah záložek je **[návrh]**. Otevírá se z nabídky ikony. OK změny uloží a hned použije, Zrušit nebo `Esc` je zahodí. Jazyk, vzhled a spouštění s Windows jdou pro rychlost přepnout i přímo v nabídce.

| Záložka | Volby |
|---|---|
| Obecné | Spouštět s Windows, jazyk, vzhled, složka screenshotů, složka videí |
| Klávesové zkratky | Hlavní zkratka |
| Formáty | Screenshot PNG (výchozí) nebo JPEG, kvalita JPEG 1–100 (výchozí 90, aktivní jen pro JPEG) |
| Video | Stejné volby jako panel ⚙ u nahrávání |

Záložka Proxy z Lightshotu tu není, protože Fastscreen nic neposílá na internet.

### Jazyky

Základní sada jazyků včetně češtiny **[zadání]**: čeština, slovenština, angličtina, němčina, polština a španělština **[návrh]**.

- Při prvním spuštění se program řídí jazykem Windows; když ho neumí, použije angličtinu.
- Jazyk jde přepnout v nabídce ikony a změna platí hned, bez restartu.
- Texty jsou oddělené od kódu, v jednom souboru na jazyk, a jsou součástí `.exe`. Chybějící text se zobrazí anglicky a automatický test hlídá, že žádný nechybí.
- Lišta a panely se přizpůsobí délce textu.

### Vzhled

Světlý a tmavý režim **[zadání]**. Výchozí je Podle systému, v nabídce ikony jde přepnout na Světlý nebo Tmavý **[návrh]**. Platí pro nabídku ikony, okno Nastavení, lištu, panely i dialogy a změna se projeví hned, i když se přepne režim ve Windows.

### Zkratka

Výchozí je PrtSc **[návrh]**. Když ji má obsazenou jiný program (třeba Lightshot nebo Výstřižky), Fastscreen to oznámí a nabídne nastavit jinou, předvyplněnou `Ctrl+Shift+S` **[návrh]**. Nastavení systému sám nemění.

### Výběr oblasti

1. Po stisku se obraz všech monitorů zmrazí a ztmaví.
2. Tažením se vybere oblast, u ní se ukazuje velikost v pixelech.
3. Oblast jde posouvat a měnit úchyty. Nové tažení mimo ni začne nový výběr.
4. Pod oblastí se objeví lišta; když se tam nevejde, zobrazí se nad ní nebo uvnitř.

```
┌───────────────────────────┐ 1280 × 720
│                           │
│      vybraná oblast       │
│                           │
└───────────────────────────┘
 [Uložit] [Kopírovat] [● Nahrávat] [⚙] [✕]
```

Klávesy: `Ctrl+S` uložit, `Ctrl+C` nebo `Enter` kopírovat, `R` nahrávat, `Esc` zrušit.

Výběr přes více monitorů: tlačítko Nahrávat je neaktivní s vysvětlením, screenshot funguje.

### Screenshot

- **Uložit** zapíše soubor PNG nebo JPEG (podle Nastavení) rovnou do složky, bez dialogu. **Kopírovat** vloží obrázek do schránky.
- Výsledek pochází ze zmrazeného obrazu, bez ztmavení a lišty. Kurzor myši v něm není.
- Po uložení krátké oznámení; kliknutí ukáže soubor ve složce.

### Nahrávání

**Rychle:** Nahrávat začne hned s posledním použitým nastavením.

**Profi:** ⚙ rozbalí panel u lišty. Volby platí hned a pamatují se.

| Volba | Hodnoty | Výchozí |
|---|---|---|
| Kvalita | Malý soubor / Vysoká | Malý soubor |
| Snímky | 30 / 60 fps | 30 |
| Zvuk počítače | ano / ne | ano |
| Mikrofon | ne / výběr zařízení | ne |
| Kurzor | ano / ne | ano |
| Odpočet | 0 / 3 s | 0 |

Po spuštění ztmavení zmizí a s počítačem se dá normálně pracovat. Kolem oblasti zůstane rámeček, který propouští kliknutí, a u něj panel:

```
● 00:42   [❚❚ Pauza]   [■ Stop]   [✕ Zahodit]
```

- Rámeček, panel a odpočet nejsou ve videu vidět, ani když leží v oblasti.
- Hlavní zkratka během nahrávání znamená Stop. Současně běží jen jedno nahrávání, takže klik na ikonu ani druhé spuštění programu při něm výběr neotevře **[návrh]**.
- Pauza se z videa vynechá a zvuk po ní zůstane sladěný.
- Zahodit se zeptá na potvrzení a soubor smaže.
- Po Stop se video dokončí, soubor se vloží do schránky jako soubor (jde vložit do chatu nebo složky) a zobrazí se oznámení.

### Formát videa [návrh]

MP4, obraz H.264 (přehraje se skoro všude), zvuk AAC 48 kHz stereo. Zvuk počítače a mikrofon se smíchají do jedné stopy. Vysoká kvalita používá vyšší datový tok, malý soubor nižší; přesné hodnoty určí stavitel zkouškou tak, aby byl text čitelný v obou.

### Ukládání

- Screenshoty: `Obrázky\Fastscreen`, videa: `Videa\Fastscreen`, obojí jde změnit v Nastavení.
- Názvy: `Fastscreen_2026-12-23_14-05-33.png` / `.jpg` / `.mp4`; při shodě se přidá číslo.
- Nastavení: soubor v `%APPDATA%\Fastscreen`. Poškozený soubor se nahradí výchozím nastavením a původní se odloží stranou.

### Když se něco pokazí

- **Složka není dostupná:** oznámení, výběr oblasti zůstane otevřený.
- **Dojde místo nebo selže kodér:** nahrávání se zastaví, program se pokusí soubor dokončit a oznámí výsledek.
- **Odpojí se mikrofon nebo změní zvukový výstup:** video pokračuje, chybějící zvuk se nahradí tichem, přijde oznámení.
- **Zapamatovaný mikrofon nebo zvukový výstup při startu chybí:** nahrává se i tak, místo něj je ticho a přijde oznámení **[návrh]**.
- **Odpojí se monitor nebo změní rozlišení:** nahrávání se ukončí a uloží.
- **Ukončení programu nebo odhlášení při nahrávání:** nejdřív se dokončí soubor. Při pádu programu nebo výpadku proudu může být rozdělané video nepoužitelné; první verze to neřeší.
- Technické podrobnosti jdou do záznamu v `%LOCALAPPDATA%\Fastscreen`.

### Vydávání verzí

Každá verze vyjde na GitHubu jako samostatný release s popsanými změnami **[zadání]** a hotovým `.exe`. Release vytvoří GitHub Actions po odeslání značky `vX.Y.Z`; popis bere z oddílu dané verze v `CHANGELOG.md` a bez něj skončí chybou **[návrh]**. Značku a push dělá uživatel nebo Claude až na jeho pokyn.

## Části programu

| Část | Odpovědnost |
|---|---|
| Aplikace | Ikona, nabídka, zkratka, jediná instance, přechody klid → výběr → nahrávání |
| Výběr | Zmrazený obraz, výběr, lišta, panel voleb |
| Screenshot | Ořez, PNG/JPEG, schránka |
| Nahrávání | Snímky, ořez, časování, pauza, předání kodéru |
| Zvuk | Zvuk počítače a mikrofon, převod formátu, míchání |
| Ovládání nahrávání | Rámeček, odpočet, panel |
| Nastavení | Okno se záložkami, načtení, uložení, spouštění s Windows |
| Texty | Překlady, volba jazyka, náhradní angličtina |

Výpočty (výběr, ořez, časová osa s pauzou, míchání zvuku, názvy souborů) jsou oddělené od volání Windows, aby šly testovat automaticky.

## Technické poznámky

- Snímání: `windows-capture` 2.x. Kódování: přímo Media Foundation (součást Windows). Kodér knihovny nevyhovuje: má neomezenou frontu snímků, nepřijme oříznutý obraz z grafické karty bez kopírování přes paměť a neřídí časy při pauze.
- Windows posílá snímek jen při změně obrazu. Při klidném obrazu se musí opakovat poslední, aby seděla délka videa i zvuk.
- Zachytávání zvuku počítače při tichu neposílá data; ticho je nutné doplnit.
- Okna programu se ze záznamu vyřadí přes `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`.
- Okna: přímo Win32 a Direct2D přes knihovnu `windows`, bez velké knihovny pro rozhraní.
- **Největší riziko** je sladění obrazu, zvuku a pauzy. Plán má začít malou zkouškou: oblast + zvuk + pauza → přehratelné MP4.

## Kdy je hotovo

- Výběr se po stisku zkratky ukáže do 200 ms na běžném počítači.
- V klidu program zabírá do 30 MB paměti a prakticky žádný výkon procesoru.
- Čtyřminutové video se zvukem má rozdíl obrazu a zvuku do 100 ms, i po několika pauzách.
- Screenshot sedí na pixel při zvětšení 100 % i 150 % a na monitoru vlevo od hlavního.
- MP4 se přehraje v aplikaci Windows a v prohlížeči.
- Ve videu není vidět rámeček ani panel.
- Po zapnutí spouštění s Windows a novém přihlášení je program u hodin a zkratka funguje.
- Nabídka, okno Nastavení, lišta, panely i dialogy jsou čitelné ve světlém i tmavém režimu.
- Všech šest jazyků je úplných a texty se vejdou do lišty i panelu.
- Automatické testy výpočtů procházejí; ostatní se ověří ručně podle seznamu.

## Na staviteli

Přesný vzhled, ikony, datové toky, rozdělení do souborů, formát nastavení a výběr drobných knihoven. Vzhled je jednoduchý **[návrh]**.
