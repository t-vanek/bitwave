# Správa vydavatelských klíčů BitWave 0.68

BUE2 odděluje klíč pro podepisování vydání od tří klíčů, které schvalují změny oprávnění. Každý podpis vyžaduje Ed25519 i ML-DSA-65. Chybějící nebo neplatná část vede k zamítnutí. Vydavatelské klíče jsou oddělené od identit v chatu.

## První sestavení

Nástroj `$p = './target/release/bitwave-publisher.exe'` vznikne příkazem `cargo build --release --bins --locked`. Pracuj v PowerShellu v kořeni repozitáře. Soukromé soubory ukládej mimo repozitář a distribuci. Příkazy vytvářejí nové soubory a odmítnou přepsat staré.

- Lokální zkouška v dosud neexistujícím adresáři používá `& $p init-local $dir`. Všechny čtyři soukromé klíče ovládá jeden účet Windows. Při ztrátě tohoto účtu může být ztracena i možnost aktualizace. Tuto sadu používej jen pro lokální sestavení.
- Pro veřejnou distribuci vytvoř tři kořenové páry na třech nezávislých offline zařízeních a vydavatelský pár na odděleném podpisovém zařízení. Na každém použij `& $p keygen $base` s vlastní cestou bez přípony. Soubor `.dpapi` ponech na původním zařízení, předávej pouze `.pub`. Otisk vypsaný při generování ověř nezávislým kanálem. Zajisti ověřenou obnovu příslušného účtu a jeho DPAPI klíčů. Kopie samotného souboru na jiném zařízení nestačí.
- Veřejné soubory spoj do první generace příkazem `& $p init $dir root1.pub root2.pub root3.pub publisher.pub`. Cílový adresář musí existovat. Pouze při založení **nové** distribuce přenes veřejný `bue_roots.json` do `src` a znovu sestav klienta i spouštěč. Starší sestavení s jinými kořeny budou vyžadovat nový důvěryhodný instalátor nebo ZIP.
- Vydanou distribuci udržuj se stejným `src/bue_roots.json`. Veškeré změny proveď navazujícími schválenými generacemi. Uchovávej všechny zveřejněné soubory `.bwkeys` a jejich nezávisle ověřené otisky. Nepodepisuj dvě větve stejné generace.

## Rotace a nouzové odvolání

V příkladu je `$dir` pracovní adresář s veřejnými dokumenty. Každý držitel kořenového klíče má svůj vlastní `$secret` na svém zařízení. Přenášej pouze žádost a částečně schválený soubor. Nový vydavatel si nechá vytvořit nový pár a předá `new.pub`.

```powershell
$p = './target/release/bitwave-publisher.exe'
$root = './src/bue_roots.json'
& $p inspect $root "$dir/1.bwkeys"
& $p propose $root "$dir/1.bwkeys" "$dir/new.pub" "$dir/request.json"
& $p review $root "$dir/request.json"
```

Pro okamžité pozastavení vydávání nahraď cestu k `new.pub` argumentem `'-'`. Pro samostatnou změnu kořenů použij `'='` a za cestu k žádosti připoj všechny tři nové veřejné klíče. Při změně kořenů jsou nutné alespoň dva hlasy ze staré i nové trojice. Společný držitel se započítá do obou skupin.

1. Každý správce ověří v `review` předchozí otisk proti vlastní poslední schválené generaci, číslo generace, vydavatele a všechny tři kořeny. Otisk `Proposal` si oba potvrdí nezávislým kanálem. Proměnnou `$expected` nastav na tento ověřený otisk.
2. První správce spustí `& $p approve $root "$dir/request.json" $expected $secret "$dir/first.json"`.
3. Druhý správce samostatně spustí `& $p review $root "$dir/first.json"` a po shodě údajů `& $p approve $root "$dir/first.json" $expected $secret "$dir/2.bwkeys"`. Při výměně kořenů přidej další hlasy stejným způsobem do nových souborů.
4. Před předáním souboru klientům musí úspěšně projít **obě kontroly**. Částečně schválený dokument může vzniknout i bez požadovaného počtu hlasů.

```powershell
& $p inspect $root "$dir/2.bwkeys"
if ($LASTEXITCODE) { throw 'Neplatný dokument' }
& $p successor $root "$dir/1.bwkeys" "$dir/2.bwkeys"
if ($LASTEXITCODE) { throw 'Chybí návaznost' }
```

Podepsaný dokument lze přetáhnout do klienta nebo načíst pomocí `BitWave.exe --import-keys cesta\2.bwkeys`. Předej ho i nezávisle na P2P, zejména při mimořádném odvolání. Pro obnovení vydávání vytvoř třetí generaci s novým vydavatelem. Vyřazené klíče ani jejich jednotlivé součásti nelze vrátit. Postupuj podle [návodu k vydání](Vydani.md) s aktuálním dokumentem a odpovídajícím soukromým klíčem. Číslo verze pro nový obsah vždy zvyš.

## Rozložení instalace a přímé aktualizace

Instalátor i přenosný ZIP obsahují kořenový spouštěč `BitWave.exe`, stav `current.json`, fyzickou složku `current` s klientem a složku `versions` pro zálohu. Balíček `.bwupdate` obsahuje přímo soubory klienta. Každé vydání musí být úplné. Historie změn klíčů musí navazovat i při vynechání několika vydání klienta.

Chybějící pole `layout` označuje starou instalaci. Při prvním přechodu má stav hodnotu `bridge`, aby spouštěč při chybě mohl spustit starého klienta v `versions/<verze>`. Při další aktualizaci má stav hodnotu `current` a i návrat k záloze obnoví stejnou fyzickou cestu. Oprava shodného vydání instalátorem přesune kompatibilního klienta ze staré struktury do `current`.

Pod zámkem `engine.lock` spouštěč před přesuny atomicky uloží záměr do `transition`. Při přerušení vrátí nedokončenou aktivaci, případně dokončí obnovu nebo přesun opravené verze. Poté platí dosavadní zkušební start, ověření záložního vydání a ochrana nejvyšší instalované verze. Při úklidu se odebírají jen známé soubory.

Při rozšíření formátu nastavení zachovej výchozí hodnoty pro chybějící pole i čitelnost posledním klientem. Přidej test načtení dat přes více vydání. Nekompatibilní generaci profilu starý spouštěč odmítne a vyžaduje nový instalátor s odpovídajícím převodem.

Při ověřování vydání předej `tools/Verify-Release.ps1` také `-EngineTestBinary` a přes `-Previous` adresář staršího kompatibilního vydání, ideálně s odstupem několika verzí.

## Co ověřuje klient

Podpisy vydání pokrývají oddělený kontext, značku BUE2, délku a přesné bajty hlavičky včetně SHA-384 archivu, platformy, verze, generace profilu a historie klíčů. Změny oprávnění mají vlastní podpisový kontext. Dokument podporuje nejvýše 64 změn, hlavička má limit 2 MiB. Před dosažením první z těchto hranic je potřeba nová verze formátu.

Stav na disku chrání DPAPI a zapisuje se pod zámkem atomickou výměnou souboru. Poškozený stav vyžaduje zásah správce. Neodstraňuj adresář BitWaveUpdate jako součást běžné opravy. Obnovení celého účtu z dřívějšího obrazu disku, zásahy s oprávněními téhož uživatele a zadržení nového seznamu klíčů mimo dosah klienta tato ochrana neřeší. Při kompromitaci ověř nejvyšší přijatou verzi. Vydání podepsané před doručením revokace mohlo být přijato, takže může být nutné samostatné obnovení z důvěryhodné instalace.

Instalátor ověřuje vloženou aktualizaci. Spouštěč i samotný ZIP získávej z ověřeného zdroje. Ověření balíčku uvnitř instalátoru neposkytuje ověření původu spouštěče ve Windows.
