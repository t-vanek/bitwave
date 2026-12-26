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

Ovládání ukázky, navigaci, dialog a rozbalovací odpovědi zajišťují nativní prvky moderních prohlížečů. Web neobsahuje JavaScript ani WebAssembly. Pro zobrazení hotové stránky není potřeba Rust, Node.js ani běžící server.

## Vydání aplikace

Verzi nabízené aplikace určuje položka `package.version` v [Cargo.toml](Cargo.toml). Při přípravě verze 0.65.0 očekává web následující soubory v nadřazeném projektu.

```text
Releases/0.65.0/
    BitWave-win-Setup.exe
    BitWave-Windows-x64.zip
    SHA256SUMS.txt
web/
    Cargo.toml
    assets/
    src/
```

Složka `Releases` je v hlavním projektu mimo Git. Archiv se zdrojovým projektem obsahuje také uvedené podklady pro sestavení. Při novém vydání přidej příslušnou složku, změň verzi v manifestu, obnov zámek závislostí přes `cargo build` a zkontroluj texty o kompatibilitě. Velikosti balíčků se vypočítají automaticky. Při neshodě SHA-256 se příprava zastaví.

Pro lokální export se zabaleným instalátorem do 25 MiB pro Sites použij novou cílovou složku. Příkaz nic nepublikuje.

```sh
cargo run --locked --release -- sites ../web-pro-sites
```

## Úpravy a ověření

- [main.rs](src/main.rs) sestavuje výstup a spouští server.
- [page.rs](src/page.rs) obsahuje české texty a komponenty stránky v Rustu s makry Maud.
- [preview.rs](src/preview.rs) definuje tři režimy ukázky. Jména a konverzace jsou fiktivní. Ukázka nepřistupuje k mikrofonu, obrazovce ani síti BitWave.
- [icons.rs](src/icons.rs) generuje SVG ikony. [styles.rs](src/styles.rs) sestavuje pravidla vzhledu pro počítač a mobil.
- [release.rs](src/release.rs) ověřuje soubory a připravuje oba druhy exportu.
- [assets](assets) obsahuje ilustrace a písmo Manrope s [licencí SIL OFL](assets/Manrope-LICENSE.txt). Zadání ilustrací jsou v [ARTWORK.md](ARTWORK.md).

```sh
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```
