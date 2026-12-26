# BitWave 0.40.0 — ověření trvalé kompakce a Merkle DAG

**Rozhodnutí pro vydání — ponechat trvalou kompakci vypnutou ve výchozím nastavení.** Zachovat možnost vědomé volby po záloze. Funkční zkoušky na dočasných datech prošly. Nezávislé bezpečnostní posouzení vlastního protokolu a nevratného odstranění originálů zatím chybí.

## Proč záleží na typu důkazu

Před převodem jde předložit konkrétní podpis ML-DSA-65 nad každou jednotlivou událostí. Po převodu zůstává hybridní podpis kořene, cesta k listu a oba individuální podpisy Ed25519. Lze ověřit, že konkrétní událost patří do skupiny potvrzené autorem a zařízením. Nelze z toho obnovit původní individuální podpis ML-DSA-65 ani prokázat jeho existenci k určitému času. To je trvalá změna toho, jaký důkaz si uživatel uchová. Pro uživatele vyžadující původní podpisy má zůstat dostupný vratný režim.

[FIPS 204](https://csrc.nist.gov/pubs/fips/204/final) definuje ML-DSA. [RFC 9162 §2.1](https://www.rfc-editor.org/rfc/rfc9162.html#section-2.1) popisuje konstrukci stromu a [§2.1.3.2](https://www.rfc-editor.org/rfc/rfc9162.html#section-2.1.3.2) ověřování příslušnosti. BitWave má vlastní formát podepisovaných dat, vlastní pravidla pro zařízení, pořadí a revokace. Shoda výpočtu stromu s referencí sama nedokládá bezpečnost tohoto celku ani certifikaci podle FIPS.

## Přesný rozsah

- Windows NT 10.0.26300.0, x64, Rust a Cargo 1.99.1, sestavení release s uzamčenými závislostmi bez jejich stahování. Dočasné místnosti se syntetickými identitami, Windows DPAPI a místní spojení QUIC. Osobní archiv uživatele se neměnil.
- Před přidáním testů se všech 189 položek v balíčku BitWave-zdroje.zip bajtově shodovalo se soubory projektu. Všechny soubory Rustu v src byly v balíčku. Všechny čtyři součty odpovídaly místnímu SHA256SUMS.txt. Jde o shodu s místním vydáním, původ binárek nebyl nezávisle ověřen.
- SHA-256 zdrojového ZIP je `6f1e552d8e0e7af46700a504f92c5a01eb8375a88985ffaffab32c17ee2d5370`.
- Kód aplikace se nezměnil. Nové testy jsou pouze pod `cfg(test)`. Referenční výpočet v Pythonu je samostatná implementace. Kontrolu provedl stejný asistent, který změnu navrhoval a implementoval. Rozsah zahrnuje ověření správnosti a obnovy. Nezahrnuje penetrační test, vyhledávání zranitelností, formální bezpečnostní důkaz ani nezávislý kryptografický audit.

## Výsledky ověření

**148 různých testů prošlo, žádný spuštěný test neselhal.** Původní běh před doplněním zkoušek měl 138 úspěšných testů. Konečný běh měl 145 úspěšných a 19 standardně vynechaných. Ze standardně vynechaných prošly ještě tři samostatně spuštěné zkoušky, měření celé konverze a dva síťové testy. Do součtu se žádný opakovaný test nezapočítává dvakrát. Dalších 16 testů, včetně stresového testu 100 000 událostí, v tomto ověření neběželo. Formátování i Clippy s varováními jako chybami prošly.

| Oblast | Kontrola a výsledek | Kde výsledek zopakovat |
|---|---|---|
| Výpočet stromu | Rust a samostatný rekurzivní výpočet v Pythonu se shodují v kořeni a SHA-256 všech 32 cest. Každá cesta má 5 otisků a 160 B bez certifikátu a dalších údajů. | `assurance_reference_tree_all_paths`, [reference.py](reference.py) |
| Identita události | Dvě po sobě jdoucí generace zachovaly každé ID, lokální pořadí, konce větví, potvrzení celého pořadí, autora, čas, obsah, odpověď, úpravu, smazání i změny reakcí. Další průchod bez nové skupiny nezvýšil generaci. | `two_generations_keep_replies_tombstones_votes_and_every_id` |
| Odlišná pořadí | Dvě repliky přijaly 130 uzlů od dvou autorů v odlišném pořadí. Každá zachovala svou posloupnost. Množina ID i konce větví byly na obou shodné. | `different_journal_orders_converge_before_and_after_pruning` |
| Odvolání zařízení | Skupina odvolaného zařízení zůstala bajtově stejná, včetně původních podpisů. Druhá skupina stejné identity na aktivním zařízení se převedla. Registrace a odvolání zůstaly samostatné. | `revoked_device_is_retained_while_active_device_is_converted` |
| Přílohy | Po odebrání přijaté přílohy z mezipaměti, převodu a restartu se podařilo znovu načíst stejný obrázek a zachovat reakci i konce větví. | `detached_photo_survives_conversion_and_page_refetch` |
| Přerušení zápisu | Tři procesy skončily bez běžného úklidu. Po zápisu zrcadla byla zachována stará generace. Po zápisu hlavního souboru a po potvrzení nové generace se obnovila nová. Ve všech třech případech zůstalo všech 32 zpráv a původní ID. Opakování převodu uspělo. | `process_exit_and_writer_policy` |
| Výchozí volba | Nová konfigurace i starý JSON bez nové volby ponechaly funkci vypnutou. V samostatných procesech se při zavření místnosti ve výchozím režimu zachovala kopie a po výslovném zapnutí se převedla. | `policy_is_explicit_for_new_and_existing_profiles`, `process_exit_and_writer_policy` |
| Přelom segmentu | Jedna skupina překlenula hranici segmentu a konce archivu. Po opravě z individuálních podpisů jiného člena zůstalo 128 trvalých skupin a původní konce větví. | `group_spanning_sealed_segment_and_tail` |
| Obnova a přenos | Stávající zkoušky zahrnují import formátů 1 až 4, obnovení kompaktní zálohy, předání třetímu klientovi po odchodu autora, synchronizaci 17 000 událostí a opravu segmentu přes místní QUIC. | `encrypted_room_backup_roundtrip`, `permanent_proofs_across_three_peers`, `mesh_17k_ordered_catchup`, `repair_from_online_member` |

### Provozní dopad

Jedno samostatné měření na tomto počítači zahrnovalo registraci zařízení, jednu zprávu s obrázkem a 4 095 dalších syntetických událostí bez samostatných těl zpráv. Celkem šlo o 4 097 uzlů a 128 skupin. Archiv se zmenšil z 15 697 258 B na 2 738 458 B, přibližně o 82,6 %. Převod trval 7,52 s a opětovné načtení 0,88 s. To není odhad pro 4 096 běžných zpráv nebo jiný disk.

Při zavření čeká zapisující část aplikace na dokončení pracovního vlákna. Během převodu musí být současně dostupná původní data, pracovní kopie i nové objekty. Před plošným nasazením je třeba změřit čas zavření a maximální nároky na místo na běžných profilech. Odstranění souborů z aktivního archivu nedokládá fyzické přepsání média podle [NIST SP 800-88 Rev. 2](https://csrc.nist.gov/pubs/sp/800/88/r2/final). Dříve pořízené exporty a kopie ostatních členů mají vlastní životní cyklus.

## Co musí předcházet změně výchozího nastavení

1. **Nezávislé posouzení formátu.** Předat přesnou revizi externímu posuzovateli. Vyžádat písemný závěr o tom, co prokazuje individuální a skupinový podpis, jak jsou vázány klíče, místnost, rozsah čítačů a pořadí, jak se zachovávají větve, revokace a historické důkazy. Do rozhodnutí zahrnout i pravidla importu a obnovy. Zaznamenat rozsah, závěry a opakované ověření po změnách.
2. **Provozní přejímka na Windows.** Výpadek testovacího procesu neznamená odpojení napájení. Ověřit i výpadek virtuálního stroje při zápisu, nízké volné místo při převodu, průběh na pomalém disku, uzamčení souborů, aktualizaci a přesun zálohy do druhého čistého profilu. Ověřit běžnou instalaci i přenosnou verzi. Procesní test používá předem zavedenou syntetickou identitu a simuluje ukončení uvnitř migrační funkce.
3. **Rozhodnutí o zachování originálů.** Pro stávající historii ponechat výslovnou volbu a nabídnout ověřitelnou zálohu před převodem. Pokud má být převod výchozí pro nové místnosti, jasně popsat význam změny a zajistit možnost ponechání originálů. Vypnutí po převodu vrátí pouze chování pro příští skupiny.
4. **Postupné nasazení.** Nejdřív dobrovolná zkušební skupina. Podmínkou rozšíření je shoda všech ID i obsahu po obnově, úspěšná obnovitelnost z nezávislé zálohy, vyřešení všech závažných připomínek a odsouhlasený dopad na zavírání aplikace. Při nesouladu zastavit další převody a zachovat obě generace k obnově.

## Opakování zkoušek

Spouštěj v pracovní kopii s doplněnými testy a s připraveným sestavovacím prostředím BitWave. Pro zkoušky použij oddělený profil. Příkazy spouštěné z kořene projektu jsou následující.

```powershell
cargo fmt --check
cargo clippy --release --offline --locked --all-targets -- -D warnings
cargo test --release --offline --locked -- --test-threads=3
cargo test --release --offline --locked assurance -- --include-ignored --test-threads=1 --nocapture
cargo test --release --offline --locked -- mesh_17k_ordered_catchup repair_from_online_member --ignored --test-threads=1
python docs/overeni-0.40.0/reference.py
```

[Regresní zkoušky](../../src/net/archive/assurance.rs) · [Ověření cest](../../src/net/archive/inclusion.rs) · [Převod a dokončení po přerušení](../../src/net/archive/prune.rs) · [Zásady úložiště](../../src/net/archive/storage.rs) · [Výsledky jednotlivých běhů](vysledky.txt)
