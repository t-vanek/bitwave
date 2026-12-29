# BitWave na webu

Zdrojový kód stránky, stylů, ikon, přípravy stahovaných souborů a lokálního serveru je v Rustu. Projekt má vlastní [Cargo.toml](Cargo.toml) a [Cargo.lock](Cargo.lock). Sestavení desktopové aplikace se nemění.

## Spuštění

V adresáři `web` spusť příkaz s aktuálním stabilním Rustem a Cargem.

```sh
cargo run --locked
```

Server v Axumu připraví stránku a zpřístupní ji na [127.0.0.1:4188](http://127.0.0.1:4188/). Naslouchá jen na místním počítači. Ukončíš ho přes Ctrl+C.

Pokud pracuješ z kořene repozitáře, použij `cargo run --locked --manifest-path web/Cargo.toml`.

## Statická verze

```sh
cargo run --locked --release -- build
```

Po sestavení otevři přímo [dist/index.html](dist/index.html). Na běžný statický hosting patří celý obsah složky `dist`. Vygenerované HTML a CSS lze kdykoliv znovu sestavit. Změny dělej v [src](src), protože další sestavení výstup přepíše.

Ukázka místnosti, přepínání srovnání, simulace platnosti a ukončení sdílení, navigace i rozbalovací odpovědi používají nativní prvky moderních prohlížečů. Web neobsahuje JavaScript ani WebAssembly. Pro zobrazení hotové stránky není potřeba Rust, Node.js ani běžící server.

Pro tisk nebo uložení do PDF použij Ctrl+P, formát A4, měřítko 100 % a vypni záhlaví a zápatí prohlížeče. Tisková úprava obsahuje úvodní přehled a všechna čtyři srovnání včetně odkazů na zdroje, nezávisle na tom, kterou aplikaci sis na webu vybral.

## Vydání aplikace

Verzi nabízené aplikace určuje položka `package.version` v [Cargo.toml](Cargo.toml). Při přípravě verze 0.85.9 očekává web následující soubory v nadřazeném projektu.

```text
Releases/0.85.9/
    BitWave-win-Setup.exe
    BitWave-Windows-x64.zip
    SHA256SUMS.txt
web/
    Cargo.toml
    assets/
    src/
```

Složka `Releases` je v hlavním projektu mimo Git. Archiv se zdroji webu obsahuje i uvedené podklady pro sestavení. Jen když složka `Releases/0.85.9` chybí, web použije místní `target/custom859/final`. U obou zdrojů ověřuje kontrolní součty SHA-256 a přítomnost `versions/0.85.9/BitWave.exe` v přenosném ZIPu. Při neshodě se příprava zastaví ještě před výměnou souborů ke stažení.

Při novém vydání přidej příslušnou složku, změň verzi v manifestu a obnov zámek závislostí přes `cargo build`. Uprav také záložní cestu a verzi v [release.rs](src/release.rs). Zkontroluj snímek instalátoru, popis novinek, požadavky na systém, podpis instalátoru a zdroje srovnání. Instalátor 0.85.9 nemá podpis Windows Authenticode. Velikosti balíčků a soubor `downloads/SHA256SUMS.txt` se počítají z výsledných souborů ke stažení.

Pro toto vydání použij statický výstup `build`. Přenosný ZIP má 26 601 791 bajtů a přesahuje limit 25 MiB na soubor, který kontroluje volitelný export `sites`. Ten se u větších vydání zastaví. Standardní sestavení zachová originální instalátor i přenosný ZIP.

## Úpravy a ověření

- [main.rs](src/main.rs) sestavuje výstup a spouští server.
- [page.rs](src/page.rs) obsahuje české texty a komponenty stránky v Rustu s makry Maud.
- [features.rs](src/features.rs) obsahuje výhody, novinky v instalátoru a příklad sdílení souboru včetně ukončení nabídky. Žádné skutečné soubory návštěvníka nečte.
- [comparison.rs](src/comparison.rs) obsahuje srovnání s Discordem bez Nitro ve skupinovém chatu, TeamSpeakem 3, Signalem a Zoomem Basic. Při změnách ověř každou variantu v odkazované dokumentaci výrobce a aktualizuj datum kontroly i rozsah srovnání. Limity BitWave vycházejí z dokumentace aplikace a ze souboru `src/files.rs` v hlavním projektu.
- [preview.rs](src/preview.rs) definuje tři režimy ukázky a šest barevných motivů podle `src/design/theme.rs` a `src/fluent_colors.rs` aplikace. Jména a konverzace jsou fiktivní. Ukázka nepřistupuje k mikrofonu, obrazovce ani síti BitWave.
- [icons.rs](src/icons.rs) generuje SVG ikony. [styles.rs](src/styles.rs) sestavuje pravidla vzhledu pro počítač a mobil.
- [release.rs](src/release.rs) ověřuje soubory a připravuje oba druhy exportu.
- [assets](assets) obsahuje ilustrace a písmo Manrope s [licencí SIL OFL](assets/Manrope-LICENSE.txt). Zadání ilustrací jsou v [ARTWORK.md](ARTWORK.md).

```sh
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```
