# Výsledek zkoušky nahrávání

Měřeno 23. 12. 2026, Windows 11, NVIDIA GeForce GTX 1650, hlavní monitor 3440 × 1440.
Signál: každé 2 s záblesk a pípnutí ve stejný okamžik. Rozdíl = pípnutí minus záblesk ve výsledném MP4.

| Nahrávka | Délka videa | Snímky | Vynechané | Největší rozdíl |
|---|---|---|---|---|
| 12 s, pauza 3 s, 30 fps | 9,000 s | 270 | 0 | 13 ms |
| 30 s, pauza 5 s, 30 fps | 25,000 s | 750 | 0 | 13 ms |
| 30 s, pauza 5 s, 60 fps | 25,000 s | 1500 | 0 | 13 ms |

Limit je 100 ms. Kontrola měřidla: se schválně špatnou očekávanou délkou `--verify` správně selže.

## Limit kodéru H.264

Prošlo s grafickou kartou i bez ní: vše od 64 × 64 do 4096 × 2304 a také 5120 × 1440.
Neprošlo: 5120 × 2880.

Rozhodnutí: `MAX_VIDEO = (4096, 2304)`. Je to hranice běžné úrovně H.264, kterou zvládnou i starší karty a přehrávače.

Dlouhé měření (4 minuty) se na přání uživatele nedokončilo. Postupné rozjíždění zvuku u delších videí tedy změřené není; proti němu je v programu srovnávání podle času zařízení a test `slow_drift_does_not_accumulate`.
