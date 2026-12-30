# Web a soubory ke stažení

[Architektura](../../Architecture.md) · [Sestavení webu](../../web/README.md)

## Odpovědnost

Sestavit stránku z vlastního [manifestu](../../web/Cargo.toml) a odpovídajících souborů vydání. Připravit místní náhled i export webu.

## Vstupní body

- [Hlavní program](../../web/src/main.rs) připravuje výstup a obsluhuje lokální náhled. [Příprava vydání](../../web/src/release.rs) vybírá zdroj a kontroluje soubory ke stažení.
- [Stránka](../../web/src/page.rs) spojuje [popis funkcí](../../web/src/features.rs), [ukázku](../../web/src/preview.rs) a [srovnání](../../web/src/comparison.rs).

## Rizika

Při změně čísla verze porovnej obsah webu s výsledkem [přípravy balíčku](../Vydani.md). Funkce dostupná jen v pracovní kopii může na webu působit jako součást staršího vydání. Ruční úpravy generovaného výstupu další sestavení přepíše.

## Ověření

Z kořene spusť `cargo test --locked --manifest-path web/Cargo.toml`. Testy zahrnují odkazy, metadata i chování při neshodě kontrolního součtu. V místním náhledu ověř názvy a velikosti souborů a přepínání zobrazení na úzké obrazovce.
