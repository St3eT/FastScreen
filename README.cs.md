<div align="center">
  <img src="assets/icon.png" width="96" alt="">
  <h1>Fastscreen</h1>
  <p><b>Vyberte oblast. Uložte screenshot, nebo z ní nahrajte video.</b></p>
  <p><a href="https://github.com/St3eT/Fastscreen/releases/latest">Stáhnout pro Windows</a> · <a href="README.md">English</a></p>
</div>

![Vybraná oblast s lištou a volbami videa](docs/images/select-cs.png)

## Co umí

- **Screenshoty:** stiskněte PrtSc, táhněte myší přes oblast a uložte ji jako PNG nebo JPEG, nebo ji zkopírujte.
- **Video stejné oblasti:** MP4 s 30 nebo 60 snímky za sekundu, jako malý soubor nebo ve vysoké kvalitě.
- **Zvuk:** zvuk počítače, mikrofon, nebo obojí.
- **Ovládání při nahrávání:** pauza, stop nebo zahození. Rámeček ani panel ve videu nejsou.
- **Rovnou ke vložení:** hotové video je ve schránce jako soubor.
- **Nepřekáží:** jeden malý `.exe` u hodin, který se umí spouštět s Windows. K internetu se nikdy nepřipojuje.
- **Světlý a tmavý vzhled** a šest jazyků: čeština, slovenština, angličtina, němčina, polština a španělština.

![Nahrávání oblasti](docs/images/record-cs.png)

## Jak začít

1. Stáhněte `fastscreen.exe` z [posledního vydání](https://github.com/St3eT/Fastscreen/releases/latest) a dejte ho tam, kde má zůstat.
2. Spusťte ho. Program není podepsaný, takže Windows může zobrazit varování: zvolte **Další informace** a **Přesto spustit**.
3. Stiskněte **PrtSc** nebo klikněte na blesk u hodin.

Je určený pro Windows 11 a Windows 10 verze 2004 nebo novější. Vyzkoušený je zatím jen na Windows 11.

Když PrtSc používá jiný program, nabídne Fastscreen jinou zkratku.

## Zkratky

| Klávesa | Co udělá |
|---|---|
| PrtSc | Výběr oblasti; běžící nahrávání ukončí |
| Ctrl+S | Uloží screenshot |
| Ctrl+C nebo Enter | Zkopíruje screenshot |
| R | Začne nahrávat oblast |
| Esc nebo pravé tlačítko | Zruší výběr |

Kliknutí levým tlačítkem na ikonu u hodin udělá totéž co PrtSc. Pravé tlačítko otevře nabídku.

## Nastavení

![Nastavení v tmavém a světlém vzhledu](docs/images/settings-cs.png)

Soubory se ukládají do `Obrázky\Fastscreen` a `Videa\Fastscreen`, pokud nezvolíte jiné složky.

## Známá omezení

- Video zabere jen jeden monitor a potřebuje oblast aspoň 64 × 64 pixelů.
- Oblast větší než 4096 × 2304 se ve videu zmenší.
- Na Windows 10 může systém kolem nahrávaného monitoru kreslit žlutý rámeček.
- Při pádu programu nebo počítače se nedokončené video nemusí přehrát.

## Sestavení

Potřebujete [Rust](https://rustup.rs) a nástroje Visual Studia pro C++.

```powershell
cargo build --release
cargo test --lib
```

Fastscreen je napsaný v Rustu a používá kodér videa z Windows, takže není potřeba nic dalšího instalovat.
