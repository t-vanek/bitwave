# BitWave 0.41.0 · Ověření obnovy historie

**Trvalá kompakce zůstává ve výchozím nastavení vypnutá.** Záloha po převodu zachová skupinový důkaz. K uchování původních individuálních podpisů potřebuješ zálohu pořízenou před převodem. Pokud ji máš, nenahrazuj ji novějším exportem.

## Přejímka na druhém počítači

1. Na prvním počítači ukonči místnost a v seznamu zvol **Záloha**. Použij nové jméno souboru a heslo s alespoň 12 znaky. Při prvním ověření zvol zkušební místnost. Vlož obrázek, odešli odpověď, uprav jednu zprávu, jinou smaž a přidej reakci.
2. Po dokončení ulož počty zpráv, událostí a trvalých skupin. Použij **Kopírovat otisk** a přenes celý údaj nezávisle na souboru. Podle délky historie může zpracování chvíli trvat. Soubor obsahuje soukromou pozvánku.
3. Na druhém počítači s Windows 11 24H2 nebo novějším použij nový profil Windows bez předchozích dat BitWave. Přenes pouze soubor `.wrroom`. Nekopíruj lokální archiv, cache klíčů nebo uživatelský profil. Spusť BitWave 0.41.0.
4. Na úvodní obrazovce zvol **Obnovit ze zálohy místnosti**, zadej heslo a klikni na **Ověřit bez přidání…**. Vyber soubor. Ověř celý otisk a tři počty proti kroku 2. Seznam uložených místností se při zkoušce nezmění.
5. Pro skutečnou obnovu vlastního autorství obnov svou Identitu ze samostatné zálohy. Zvol **Obnovit ze zálohy místnosti → Obnovit…**. Před připojením dalších členů ověř po restartu obrázek, odpověď, úpravu, stav smazané zprávy a reakci. Starší chybějící přílohy nelze obnovit ze zálohy, ve které už nebyly.
6. Zaznamenej verzi Windows a BitWave, typ instalace, oba otisky a počty, úspěch po restartu a případnou chybu. Zopakuj v samostatných čistých profilech pro přenosnou a instalovanou verzi. Při neshodě zastav převody, ponech původní profil i obě zálohy a zkontroluj, zda porovnáváš stejný export.

Otisk je SHA-256 v Base64 URL bez výplně. Zahrnuje závazek k pořadí událostí v dané záloze a ke stavu DAG, podepsané profily, ID konfliktních uzlů a seřazené identifikátory a otisky uložených těl zpráv včetně dostupných obrázků. Nezahrnuje heslo, šifrovací náhodnost DPAPI ani lokální vlastnictví. Otisk slouží k porovnání obnovy konkrétního snímku. Dvě samostatně synchronizované repliky mohou mít jiné pořadí událostí. Údaj sám nedokládá aktuálnost ani úplnost vůči ostatním členům.

## Jak BitWave zapisuje data

- [Zápis na disk](../../src/net/durable.rs) používá dočasný soubor ve stejné složce, synchronizaci souboru a přejmenování přes [MoveFileExW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-movefileexw) s příznakem WRITE_THROUGH. Pro veřejné klíče a přenos rozpracované obnovy se nepovoluje přepsání existujícího cíle.
- Dostupné místo pro účet Windows zjišťuje [GetDiskFreeSpaceExW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getdiskfreespaceexw). Před kompakcí se kontroluje dvojnásobek velikosti archivu plus 64 MiB. Před zveřejněním se kontrolují konkrétní velikosti souborů s rezervou 32 MiB. Kapacita se nerezervuje.
- [Kontrolní body](../../src/net/archive/segments.rs) používají zrcadlo, hlavní soubor a dvě potvrzení generace. Neshoda otisků u stejné generace zastaví čtení. [Kompakce](../../src/net/archive/prune.rs) kontroluje novou generaci v pracovní složce i po přesunu objektů. Před odstraněním originálů znova načte potvrzenou historii a ověří těla zpráv. Po přerušení se úklid opakuje podle záznamu převodu.
- [Import](../../src/net/archive/backup.rs) má vlastní pracovní složku. Po přerušení při přesunu vyber znovu stejný soubor. Obnova zkontroluje shodu se zpracovaným snímkem, dokončí přesun a zapíše seznam místností po ověření cíle. [Zkušební obnova](../../src/net/archive/restore_check.rs) používá dva procesy a dočasnou složku LOCALAPPDATA. Heslo dostane první proces přes standardní vstup. Druhý proces načte archiv bez hesla ze vzniklého profilu.

## Rozsah a omezení

Celkem prošlo 153 různých testů. Z toho bylo 147 běžných a šest spuštěných samostatně. Zbylých 14 vynechaných testů neběželo. Prošla kontrola formátování, Clippy, přenos aktualizace přes P2P a příprava podepsaného balíčku Velopack v izolované kopii 0.40.0. Instalátor a soubory EXE nemají podpis Authenticode.

- [Zkoušky kompakce](../../src/net/archive/assurance.rs) ukončují proces v šesti fázích. Samostatně se simulují nedostatek místa před začátkem i po přípravě a chyba Windows 112 při přejmenování. Další test zablokuje zápis skutečným otevřeným souborem, vloží prodlevu a ověří opakování. Poškození jedné kopie potvrzení se opraví. Při poškození obou se čtení zastaví.
- Zkouška s programem z přenosného ZIPu použila 46 záznamů a 50 událostí, včetně obrázku, odpovědi, reakce, úpravy, smazání, přezdívky a avataru. Kontrola proběhla před nahrazením cílové zálohy i z uloženého souboru. Obě varianty prošly před kompakcí a po ní. Chybné heslo bylo odmítnuto.
- Na této sestavě trval převod syntetické historie se 4 097 událostmi a 128 skupinami 10,65 s. Velikost sledovaných souborů klesla z 15 697 552 na 2 738 752 bajtů. Opětovné načtení trvalo 1,21 s. Výsledek závisí na disku, obsahu a souběžné zátěži.
- Ověření proběhlo pod stejným účtem Windows. Dosud chybí fyzický druhý počítač s jiným účtem DPAPI, spuštění běžného instalátoru, skutečně plný nebo pomalý disk, tvrdé vypnutí samostatného testovacího virtuálního stroje při zápisu a nezávislé posouzení podpisového formátu. Výpadek může ztratit změny od posledního úspěšného uložení. Kopie na stejném disku neřeší jeho úplnou poruchu.
- Při další přejímce použij izolovaný virtuální stroj s jednorázovou zkušební místností a kopií mimo virtuální disk. Opakuj přerušení ve fázi přípravy dat, výměny kontrolního bodu, zápisu potvrzení a úklidu. Po restartu ověř otevření předchozí nebo nové úplné generace, zachování ID, zobrazení zpráv a dokončení dalšího uzavření. Vyzkoušej i samostatný testovací disk s malou kvótou. Při neshodě zachovej obě generace a pozastav rozšíření funkce.

## Opakování v sestavovacím prostředí

```powershell
cargo fmt --check
cargo clippy --release --offline --locked --all-targets -- -D warnings
cargo build --release --offline --locked
cargo test --release --offline --locked -- --test-threads=3
$env:BITWAVE_VERIFY_EXE = (Resolve-Path ./target/release/bitwave.exe).Path
cargo test --release --offline --locked verify_release_restore -- --ignored --nocapture
cargo test --release --offline --locked -- mesh_17k_ordered_catchup repair_from_online_member measure_full_segment_conversion --ignored --nocapture --test-threads=1
```

Pro zkoušku zabalené verze nastav BITWAVE_VERIFY_EXE na cestu k souboru `current/BitWave.exe` z rozbaleného ZIPu.

[Výsledky zkoušek](vysledky.txt) · [Podmínky změny výchozího nastavení z verze 0.40.0](../overeni-0.40.0/README.md)
