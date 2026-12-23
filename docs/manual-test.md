# Ruční ověření verze 0.1.0

Provedeno 23. 12. 2026 na Windows 11 (build 26300), GTX 1650, monitory 3440 × 1440 a 1920 × 1080 (vlevo), oba se zvětšením 100 %. Program ovládal skript zprávami do jeho oken.

## Kdy je hotovo

| Podmínka | Výsledek |
|---|---|
| Výběr do 200 ms | Splněno: 85–142 ms |
| V klidu do 30 MB paměti | Splněno: pod 1 MB fyzické paměti pár vteřin po skončení práce, program ji vrací Windows. Vyhrazená paměť včetně ovladače grafiky je 100–200 MB a při opakovaném otevírání neroste (24 otevření). |
| Rozdíl obrazu a zvuku do 100 ms | Částečně: 13 ms u videí do 30 s. Čtyřminutové měření bylo vynecháno na přání uživatele. |
| Screenshot sedí na pixel | Splněno na levém monitoru při 100 %. Zvětšení 150 % **neověřeno** na skutečném monitoru, jen výpočet výběru v seznamech má test. |
| MP4 se přehraje | Splněno: v prohlížeči založeném na Chromiu i dekodérem z Windows. Drobný text (11 px) je čitelný v obou kvalitách. |
| Rámeček ani panel nejsou ve videu | Splněno: snímek obrazovky při nahrávání je neobsahuje. |
| Spouštění s Windows | Zápis nastavení testován výpočtem, skutečné přihlášení **neověřeno**. |
| Čitelnost ve světlém i tmavém vzhledu | Splněno: lišta a Nastavení. Tmavá nabídka ano, světlá nabídka neprohlédnuta. |
| Šest jazyků se vejde | Splněno: lišta a všechny záložky Nastavení. |

## Když se něco pokazí

| Situace | Výsledek |
|---|---|
| Složka není dostupná | Splněno: výběr zůstane otevřený u screenshotu i videa. |
| Obsazená zkratka | Splněno: nabídne jinou. |
| Chybějící mikrofon | Splněno automatickým testem. |
| Ukončení Windows při nahrávání | Splněno napodobením zprávy `WM_QUERYENDSESSION`: video se dokončilo za 0,24 s. Ukončení programu hned po Stop: 3 ze 3 videí v pořádku. Skutečné odhlášení **neověřeno**. |
| Změna monitorů při výběru | Splněno napodobením zprávy: výběr se zavře. |
| Odpojení monitoru při nahrávání, plný disk | **Neověřeno.** |
| Windows 10 | **Neověřeno.** |
