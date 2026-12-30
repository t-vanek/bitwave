# Příprava vydání BitWave

Tento postup platí pro samostatný instalátor, přenosný ZIP a aktualizace BUE. Pro balíček MSIX použij [návod pro Microsoft Store](MSIX.md).

## Před sestavením

1. Urči vydávanou revizi. Ověř, že obsahuje i potřebné nové soubory. Pro změněný obsah použij nové číslo verze v [Cargo.toml](../Cargo.toml).
2. Slaď popis chování v dokumentaci, webu a poznámkách. Zahrň pouze funkce doložené pro danou revizi.
3. Proveď [sestavení a kontroly](Vyvoj.md). Připrav odpovídající [vydavatelské klíče a veřejný dokument](BUE.md). Soukromé soubory ponech mimo repozitář a distribuci.

## Poznámky pro aktualizátor

[Klient](../src/updates.rs) v `notes()` přečte prvních **16 384 bajtů** souboru `README.md` z balíčku. V [kořenovém README](../README.md) ponech jeden pár značek `<!-- release -->` a `<!-- /release -->` včetně koncové značky v tomto rozsahu. Po oříznutí okrajových mezer zobrazí nejvýše **1 400 znaků**. Do bloku patří verze a stručný dopad změn pro uživatele.

Z kořene spusť `./tools/Verify-Docs.ps1`. Kontroluje skutečnou délku včetně případného BOM i délku po převodu na CRLF. Poznámky musí začínat názvem BitWave a aktuální verzí z manifestu. Před vydáním přesuň potvrzené změny z oddílu Nevydáno do nové verze v [historii](../CHANGELOG.md). V [přehledu stavu](../Project-state.md) uprav verzi a odliš dosud nevydané funkce.

## Automatická příprava

Po sestavení mediální knihovny spusť `./tools/Verify-Project.ps1 -Scope Release`. Tento krok ověří [celou sadu](testing/README.md), sestaví programy a prověří doprovodný archiv. Pokud selže, před vydáním vyřeš příčinu. Kontrola nepodepisuje ani nepublikuje.

Pro už připravený balíček přidej `-Release $release -TestBinary $clientTests -EngineTestBinary $engineTests`, případně `-Previous $previous`. Cesty zadávej absolutně nebo od kořene projektu. Po úspěšných kontrolách se spustí ověření balíčku včetně startu testovacích aplikací a porovnání README. Používej testovací programy ze stejné revize.

## Sestavení a kontrola balíčku

Následující příkazy jsou šablona pro pověřeného vydavatele. Nastav `$release` na nový adresář vydání, `$privateKey` na cestu k soukromému souboru a `$policy` na platný soubor `.bwkeys`. Pro `$clientTests` a `$engineTests` použij skutečné cesty k testovacím programům klienta a spouštěče z výstupu prvního příkazu.

```powershell
cargo test --release --no-run --locked
./tools/Publish.ps1 -Target ./target -Releases $release -PrivateKey $privateKey -KeyPolicy $policy
./tools/Verify-Release.ps1 -Release $release -TestBinary $clientTests -EngineTestBinary $engineTests -Target ./target
```

Od druhého vydání BUE2 přidej ke kontrole `-Previous` s cestou k předchozímu vydání. Výsledky [ověření](../tools/Verify-Release.ps1) přilož k úkolu. Pro případný přechod z Velopacku ověř zvláštní parametry `-LegacyBridge`, `-LegacyPrivateKey` a `-Vpk` v [balicím skriptu](../tools/Publish.ps1).

Před distribucí porovnej `current/README.md` v přenosném ZIPu s připraveným souborem. [Seznam souborů spouštěče](../src/bin/bitwave-engine/layout.rs) a ověření ZIPu počítají s konkrétním obsahem. Ostatní návody z repozitáře se nepřibalují. K samostatné distribuci patří také `BitWave-FFmpeg.zip` s [podklady pro nové sestavení knihovny](../media/RELINK.md).
