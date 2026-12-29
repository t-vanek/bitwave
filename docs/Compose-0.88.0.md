# BitWave 0.88.0 · České našeptávání bez AI

V **Nastavení → Chat a zprávy → Našeptávač** lze vybrat základní nebo chytrý režim. Výchozí chytrý režim po 120 ms klidu ukáže nejvýše tři návrhy. Automatické opravy a změny pořadí podle uživatelských voleb jsou ve výchozím stavu vypnuté.

| Vyzkoušej | Očekávané chování |
| --- | --- |
| Napiš „Pošlu ti“, počkej a stiskni Ctrl + → | Přibude jen další slovo. Pokračování ještě můžeš změnit nebo skrýt. |
| Vyber návrh šipkami a stiskni Tab | Do zprávy se přidá celý vybraný návrh. Ctrl + Z obnoví původní znění. |
| Napiš „Děti si včera hráli“ | Lišta nabídne „Děti si včera hrály“. Gramatické návrhy vyžadují potvrzení. |
| Napiš „Rodiče a děti si včera hráli“ | Pravidlo pro shodu nemá opravovat poslední část složeného podmětu. |
| Napiš „Rodiče děti viděli“ | Gramatika nemá předmět „děti“ zaměnit za podmět a změnit sloveso. |
| Napiš „jakko“ | Mezi návrhy mohou být současně oprava „jako“ a doplnění „jakkoliv“. Odlišuje je barva a přístupný popis. |
| Stiskni Esc | Návrh se skryje. Samotný náhled nikdy není součástí odeslané zprávy. |
| Vypni růst editoru a piš v úzkém panelu sdílení | Posun respektuje hranice řádků. Pokud se první slovo pokračování nevejde, zůstane návrh v liště. |
| Vytvoř společnou zkratku a pak stejnou zkratku v jedné připojené místnosti | V této místnosti má přednost místní znění. Po odstranění místního znění se opět použije společné. |

## Zkratky a ukládání

V **Nastavení místnosti → Můj seznam → Moje zkratky v této místnosti** lze přidat 64 osobních zkratek pro danou místnost. Celkem jich může být 512 v místnostech a dalších 64 společných. Zkratka má 2 až 16 písmen a její rozvinutí až 96 znaků. Zkratky fungují v chytrém režimu i při vypnutém ukládání voleb. Ostatní členové je nevidí.

Zkratky a volitelná počítadla preferencí jsou v místním šifrovaném souboru `compose.dpapi`. Volby jsou uložené pod otisky a neobsahují texty zpráv. Zkratky obsahují výslovně zadané dvojice zkratka a text. Při prvním načtení se rozpozná i dosavadní formát. První změna uloží novou verzi. Verze 0.87.0 ji neumí číst.

První načtení probíhá synchronně. Zápis, kontrolu předchozího obsahu a šifrování vyřizuje pracovní vlákno. Během zápisu drží ve frontě jen poslední požadovaný stav. Při běžném zavření nebo zamčení se čeká na dokončení. Při násilném ukončení může poslední neuložená změna chybět. Na chybu zápisu upozorní nastavení a nabídne opakování. Nepoužívá se historie chatu, místní model ani cloudová služba.

## Veřejná data a opakování měření

K existujícímu slovníku a četnostem přibylo 56 179 jednoslovných položek, 14 248 dvojic a 2 602 trojic z [UD Czech CAC r2.15](https://github.com/UniversalDependencies/UD_Czech-CAC/tree/r2.15). Slovníky se překrývají. Tabulka používá pouze trénovací část a zpracovává stažené tvary jako jedno slovo. [Původ a licence CC BY-SA 4.0](../vendor/cs_CZ/USAGE.md). Soubor `cs_cac-ud-train.conllu` patří do `target/compose-0880`. Spuštěním `python tools/build-compose.py` se znovu vytvoří `vendor/cs_CZ/cs_usage.tsv` s SHA-256 `24cc98a28c3a5558d08b4ac0ef2113fbfe56f2de845a06999ee93e7b35b99f22`.

Pro testy stačí místní kopie následujících dat. Sestavená aplikace tyto testovací soubory nečte.

- [UD Czech CAC](https://universaldependencies.org/treebanks/cs_cac/) ve verzi r2.15, soubory dev a test uložené jako `target/cs_cac-ud-dev-r2.15.conllu` a `target/cs_cac-ud-test-r2.15.conllu`. Jde o regresní vzorek používaný i při vývoji.
- [GECCC](https://github.com/ufal/GECCC) ze souborů `data/dev/sentence.m2` a `data/test/sentence.m2` uložených jako `target/compose-0880/geccc-dev.m2` a `target/compose-0880/geccc-test.m2`. Při vývoji se používá dev. Testovací část je oddělená.
- [UD Czech PUD](https://universaldependencies.org/treebanks/cs_pud/) ve verzi r2.15, soubor `target/compose-0880/cs_pud-ud-test.conllu`. Jde o další oddělený test bez ladění na jednotlivých větách. Otisky souborů GECCC a PUD ověřuje [test](../src/app/spell/checks.rs).

```powershell
cargo test --release --locked --bin bitwave -- app::spell:: app::fluent_review:: --nocapture
cargo test --release --locked --bin bitwave -- app::spell:: --ignored --nocapture
```

U doplňování se počítá přesná shoda v prvních třech návrzích. Pro tři počáteční písmena se testují slova s alespoň pěti malými písmeny, pro pět počátečních písmen s alespoň šesti. Testovací množiny mají různou velikost. U GECCC se zkouší jedno slovo o 3 až 22 písmenech s ručně označenou opravou R:SPELL od prvního anotátora. U konců vět se posuzují poslední čtyři slova psaná malými písmeny s posledním slovem dlouhým alespoň pět písmen. Referenční text končí před závěrečnou interpunkcí. Shoda vyžaduje celý přesný výstup včetně případné interpunkce návrhu. Věty mohou v původním znění obsahovat chyby. Zvlášť se vyhodnocuje 24 ručně připravených chatových scénářů. Žádné z těchto měření nepoužívá soukromé konverzace uživatelů BitWave.

## Výsledky 0.88.0

| Vzorek | Měření | Výsledek |
| --- | --- | ---: |
| CAC, známý | Po 3 písmenech bez kontextu | 2 699 / 11 000 (24,5 %) |
| CAC, známý | Po 5 písmenech bez kontextu | 3 959 / 8 988 (44,0 %) |
| CAC, známý | Doplnění diakritiky ve slovníku na prvním místě | 7 800 / 9 626 (81,0 %) |
| CAC, známý | Doplnění diakritiky ve slovníku v první trojici | 8 484 / 9 626 (88,1 %) |
| CAC, známý | Změny původních slov se zapnutými automatickými opravami | 0 / 16 831 |
| PUD, oddělený | Po 3 písmenech bez kontextu | 2 013 / 7 797 (25,8 %) |
| PUD, oddělený | Po 5 písmenech bez kontextu | 2 733 / 6 023 (45,4 %) |
| PUD, oddělený | Změny původních slov se zapnutými automatickými opravami | 8 / 14 235 (0,056 %) |
| GECCC test | Oprava skutečných jednoslovných chyb | 596 / 1 414 (42,15 %) |
| GECCC test | Poslední slovo po třech písmenech s kontextem | 762 / 3 123 (24,4 %) |
| GECCC test | Poslední slovo zcela bez počátečních písmen | 36 / 3 123 (1,15 %) |
| GECCC test | Poslední dvě slova zcela bez počátečních písmen | 2 / 3 123 (0,064 %) |
| Připravené scénáře | Přesné dokončení včetně interpunkce | 16 / 24 |
| Z toho víceslovné | Přesná shoda u pokračování obsahujících mezeru | 4 / 5 |

U 0.87.0 na stejných 11 000 výskytech CAC uspělo po třech písmenech 1 661 návrhů (15,1 %). Přínos nové verze na tomto vzorku je 9,4 procentního bodu. Měření diakritiky zachycuje samotný slovník po umělém odstranění znamének. Osm změn ve vzorku PUD je indikátor rizika automatických úprav. Jejich správnost nebyla ručně posouzena. Pro volné pokračování vět bez vodítka mají pravidla malé pokrytí. Po první nezávislé revizi se měření opakovalo se stejnými soubory. Úpravy vycházely z revize pravidel a ze zkonstruovaných příkladů. První běh na PUD měl 2 736 zásahů po pěti písmenech, první běh na GECCC měl 32 přesných dalších slov. Po úpravě pořadí tedy tři zásahy na PUD ubyly. Počet přesných oprav R:SPELL zůstal stejný. Skóre na připravených scénářích nelze zobecnit na jiné konverzace.

### Provozní zkoušky

Testy ověřují i svislý ořez editoru, zkratky ve dvou místnostech, migraci původních voleb, šifrovaný zápis, dokončení zápisu posledního stavu při ukončení a detekci souběžné změny souboru. Test ovládání používá simulovaný panel sdílení s rozlišením 3 840 × 2 160 a náhradní texturou. Při měření zobrazení prvního návrhu je umělá prodleva vypnutá. Přijetí a skrytí návrhu se zkouší nad dočasným profilem s následným načtením skutečně zapsaných počítadel. Měření nezahrnuje živý přenos 4K, zátěž hardwarového enkodéru či hlasový výstup čtečky.

| Medián tří následných samostatných běhů na jednom testovacím vláknu | Klasická edice | Testovací MSIX |
| --- | ---: | ---: |
| První viditelný návrh při nulové prodlevě | 4,35 ms | 4,76 ms |
| Snímek rozhraní s přijetím návrhu a zapnutým řazením | 94,3 µs | 92,5 µs |
| Snímek rozhraní se skrytím návrhu a zapnutým řazením | 66,4 µs | 77,9 µs |
| Předání jedné z 96 změn ukládacímu vláknu, medián v běhu | 2,3 µs | 1,7 µs |
| Dokončení zápisu při ukončení po 96 změnách | 6,90 ms | 7,32 ms |

V hlavním běhu s paralelními testy se první návrh zobrazil za 4,78 ms u klasické edice a za 9,80 ms u sestavení pro MSIX. V obou případech běžel testovací proces se stejnou funkcí editoru. Aplikace se neinstalovala. Závěrečné protokoly jsou v `target/review-0880/classic-final` a `target/review-0880/final`.

## Nezávislé hodnocení po opravách

**62 bodů z 80, průměr 7,75/10.** Reviewer samostatně zkontroloval kód, snímky rozhraní a protokoly. Minulá verze měla 64 bodů. V tomto kole už reviewer znal výsledky na skutečných chybách a nepřipravených větách. Pro porovnání verzí na shodných datech je k dispozici třípísmenná zkouška CAC.

| Oblast | Body z 10 | Pozorování reviewera |
| --- | ---: | --- |
| Český pravopis a překlepy | 6 | „Jakko“ může dostat nabídku opravy i delšího slova. Na GECCC se podařilo najít 596 přesných oprav ze 1 414. |
| Diakritika a gramatika v kontextu | 7 | Zohlednění předchozích slov opravilo případ „Rodiče děti viděli“. Seznam rozpoznaných sloves a podmětů je omezený. |
| Doplňování slov a vět | 5 | U připravených vět je výsledek příznivější než u nepřipravených konců vět. Měření přesné shody neuzná jinou užitečnou formulaci. |
| Vzhled, čitelnost a adaptivní rozložení | 9 | Napsaná část má odlišnou barvu než náhled. Úzký panel zobrazuje i šipky a zavření. Bez kurzoru je hlavním rozlišovacím znakem barva. |
| Ovládání klávesnicí, myší a přístupnost | 8 | Klávesnice, kliknutí i vrácení úpravy prošly testy. Popis opravy je ve stromu přístupnosti. Chybí poslech čtečky. |
| Bezpečnost úprav a ochrana odkazů, kódu a jmen | 9 | Potvrzení kontroluje aktuálnost návrhu, polohu kurzoru a výběr. Při zapnutí automatických změn zůstává riziko nechtěného zásahu. |
| Soukromí, personalizace a nastavení | 9 | Volitelné šifrované preference lze oddělit po místnostech. Uklidit počítadla lze zatím jen pro všechny chaty najednou. |
| Výkon a stabilita | 9 | Zahřáté výpočty nad 15 tisíci znaky trvaly v hlavním testu v mediánu 0,21–0,67 ms. Živý přenos nebyl součástí zkoušky. |

Reviewer doporučil jako další krok porovnávat krátká a víceslovná pokračování ve stejném pořadí podle jejich užitečnosti. Dnes mají běžná slova přednost před doplňkovou nabídkou z veřejných trojic. Nalezení „k dispozici“ pro „dnes bude“ uvnitř slovníku samo o sobě nezaručuje zobrazení na liště.
