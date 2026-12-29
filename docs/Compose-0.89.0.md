# BitWave 0.89.0 · Český našeptávač

Otevři **Nastavení → Chat a zprávy → Našeptávač**. Výchozí chytrý režim nabídne po 120 ms klidu nejvýše tři možnosti. QWERTZ je výchozí. Pro klávesnici s horním řádkem QWERTY změň rozložení v nastavení. Návrhy vznikají v aplikaci podle pravidel a tabulek četností, bez lokální nebo cloudové AI. Našeptávač neodesílá rozepsaný text ani neprochází historii chatu.

## Jak návrhy používat

| Vyzkoušej | Výsledek |
| --- | --- |
| Napiš „pripojym“, „vydim“ nebo „mikrofln“ | Mezi návrhy hledej „připojím“, „vidím“ nebo „mikrofon“. |
| Napiš „Dnes bude “ s mezerou | Krátká slova i víceslovná pokračování, třeba „k dispozici“, soutěží o stejné tři pozice. |
| Napiš „Přijdu do místnost“ | Gramatická oprava „Přijdu do místnosti“ čeká na potvrzení. |
| Stiskni ↑ nebo ↓ a Tab | Vybereš a potvrdíš návrh. Alt + 1 až 3 přijme viditelnou možnost rovnou. Skrytou možnost nejprve zobrazí. Potvrď ji samostatně třeba klávesou Tab. |
| Stiskni Ctrl + → u delšího pokračování | Přidáš jedno slovo. Esc skryje zbytek a Ctrl + Z vrátí úpravu. |
| Přidej vlastní oblíbenou frázi | V chytrém režimu ji vyvoláš prvními třemi písmeny na začátku řádku. Oblíbené fráze jsou společné pro všechny chaty. |
| Otevři nastavení místnosti → Můj seznam | Vlastní slovník této místnosti chrání uvedená slova před opravami. V jiné místnosti slovo chráněné není. |

**Návrhy podle dění v místnosti** jsou volitelné. V otevřené místnosti se vyhodnocuje dostupný hovor, vypnutý mikrofon, sledování nebo vysílání sdílené obrazovky a stahování. Například při sdílení se po „Vidíte“ nabídne „moji obrazovku?“. Přepnutí místnosti nebo změna aktivity zneplatní starou nabídku. Do soukromých zpráv se kontext aktivity nepřenáší.

## Přesnost a soukromí

- Opravy vyhledávají vložené, chybějící, zdvojené a prohozené znaky, sousední klávesy a vybrané české záměny. Kandidáty ověřuje český slovník. Přednost má přesná zkratka a zvláštní pravidla češtiny. Zbývající návrhy se řadí podle druhu, četnosti, náročnosti opravy, předchozích slov, délky doplnění a případné uživatelské volby. Váhy jsou pevné, skóre není pravděpodobnost.
- Automatické změny jsou standardně vypnuté. Pokud je povolíš, platí pro dokončené slovo s jednoznačnou opravou a dalšími podmínkami četnosti. U počátečního velkého písmene je práh vyšší. Rozšířené hledání překlepů, šablony a gramatika vyžadují výběr uživatele.
- Volitelné řazení ukládá nejvýše 2 048 voleb jako identifikátory s vahou, počty přijetí a skrytí a dnem poslední volby. Při načtení se vyřadí volby nepoužité alespoň 90 dní. Konkrétní volbu lze zapomenout podle znění návrhu. Výchozí rozsah po zapnutí řazení je po jednotlivých uložených místnostech.
- Soubor `compose.dpapi` chrání Windows DPAPI. Samostatně zadané fráze, zkratky a slova se ukládají včetně textu. Limit je celkem 128 oblíbených frází a 512 slov napříč slovníky místností. Automatické vyřazování voleb tato data nemaže. Verze 0.89.0 načte starší formáty 1 a 2. Po zápisu formátu 3 starší verze tyto předvolby nepřečtou.

## Sestavení slovníků

V repozitáři jsou hotové tabulky. Při použití aplikace ani při běžné kompilaci se žádný korpus nestahuje. Zdroje, autoři a licence jsou v [USAGE.md](../vendor/cs_CZ/USAGE.md) a v exportu veřejných slovníků. K obnovení dat slouží [build-compose-089.py](../tools/build-compose-089.py). Ověřuje přesné SHA-256 vstupů a vyžaduje následující soubory.

| Soubor | Zdroj |
| --- | --- |
| `target/compose-0890/full.txt` | FrequencyWords, česká tabulka OpenSubtitles 2018 |
| `target/compose-0890/train.m2` a `train.gold` | GECCC, data/train/sentence.m2 a sentence.gold |
| `target/compose-0890/ces.tsv.bz2` | Tatoeba, podrobný český export s autory. Průběžný export se mění, nová revize vyžaduje nové ověření dat. |
| `target/compose-0880/cs_cac-ud-train.conllu` | UD Czech CAC r2.15, trénovací část |

Index obsahuje 520 000 slovních tvarů. Hledání přes vynechání znaku je záměrně omezeno na 145 000 nejčastějších tvarů a pro dvě vynechání na 45 000. Kontextová tabulka obsahuje 468 368 dvojic, 250 000 trojic, 100 000 čtveřic a 30 000 pětic. Ojedinělé návaznosti mohou ovlivnit pořadí při psaní. Nové pokračování z četnostní tabulky vyžaduje opakovaný výskyt. Kombinace šablon nepředstavují samostatně ověřené věty.

## Ověření

Vstupní data pro testy jsou popsána v [postupu 0.88.0](Compose-0.88.0.md). Vývojové a testovací části GECCC, testovací a vývojová část CAC ani PUD se nepoužívají k sestavení indexů.

```powershell
cargo test --release --locked --bin bitwave app::spell::
cargo test --release --locked --bin bitwave app::spell:: -- --ignored --nocapture --test-threads=1
```

## Porovnání na stejných datech

| Zkouška | 0.88.0 | 0.89.0 |
| --- | ---: | ---: |
| GECCC test · jednoslovné opravy | 596/1414 (42,15 %) | 728/1414 (51,49 %) |
| GECCC test · poslední slovo po třech písmenech v kontextu | 762/3123 (24,40 %) | 1233/3123 (39,48 %) |
| GECCC test · celé poslední slovo po mezeře | 36/3123 (1,15 %) | 224/3123 (7,17 %) |
| GECCC test · obě poslední slova po mezeře | 2/3123 (0,06 %) | 22/3123 (0,70 %) |
| PUD · po třech písmenech bez věty | 2013/7797 (25,82 %) | 2585/7797 (33,15 %) |
| PUD · po pěti písmenech bez věty | 2733/6023 (45,38 %) | 3361/6023 (55,80 %) |
| CAC · po třech písmenech bez věty | 2699/11000 (24,54 %) | 3244/11000 (29,49 %) |
| CAC · po pěti písmenech bez věty | 3959/8988 (44,05 %) | 4667/8988 (51,92 %) |
| CAC · samostatný slovník diakritiky, první tři shody | 8484/9626 (88,14 %) | 8484/9626 (88,14 %) |
| Připravené chatové příklady | 16/24 (66,67 %) | 20/24 (83,33 %) |

Úspěch vyžaduje přesnou shodu s předlohou mezi nejvýše třemi návrhy, včetně velikosti písmen. U GECCC jde o vybrané jednoslovné opravy R:SPELL a o zakončení s posledním slovem dlouhým alespoň pět písmen. Test dokončení slova v kontextu dostane tři předchozí slova a první tři písmena. Jiné smysluplné věty se mezi přesné shody nepočítají. Připravené příklady ověřují známé situace v chatu. Z jejich výsledku nelze odvozovat úspěšnost v běžné konverzaci.

- Správná první volba mezi jednoslovnými opravami GECCC test vyšla v 590 z 1 414 případů (41,73 %). K dalším 138 přesným opravám se uživatel dostal druhou nebo třetí volbou.
- U vývojové části GECCC bylo 722 přesných oprav z 1 494. U zbývajících 772 chyb zvláštní diagnostika znovu spustila samotné vyhledávání překlepů bez kontextu. U 348 chyb se správný tvar ve zkráceném seznamu našel a u 424 chyb chyběl. Rozdíl může způsobit pořadí, upřednostnění jiné kategorie nebo ochranná podmínka před vyhledáváním.
- Při výslovném zapnutí obou druhů automatických oprav se z 14 235 slov v PUD změnila 2 slova, v předchozí verzi 8. V CAC se nezměnilo žádné z 16 831 slov. Test zjišťuje počet změn, jejich správnost vyžaduje posoudit větu.
- Samostatný slovník po odstranění diakritiky vybral na první pozici správný tvar 7 800krát z 9 626 slov v CAC. Stejnou hodnotu měla 0.88.0. Hodnota nepopisuje nové řazení návrhů uvnitř věty.
- Ve všech sedmi regresních příkladech (pripojym, mikrofln, nefungje, vydim, obrazovkuuu, dobryy, jakko) byl očekávaný tvar mezi návrhy.

## Opravy po první kontrole

České pravidlo rozlišuje „Mám problém se zvuk“ a „Seká se zvuk“. Rozhoduje předchozí podstatné jméno. Test zahrnuje i „Ztrácí se zvuk“ a „Zpožďuje se zvuk“. Lišta v užším prostoru ukazuje pořadí variant, pokud se do ní vejde. Věty i úzké návrhy kontroluje nový test přijetí přes Alt a číslo, včetně toho, že skrytá alternativa nejdřív změní jen výběr. Nápis na tlačítku se používá také pro uložení a zapomenutí preferované volby.

## Výsledky ověření obou edic

Při sestavení 0.89.0 prošlo v každé edici 360 vybraných testů aplikace, vzhledu a úložiště. Z 15 vynechaných specializovaných testů se dodatečně spustily všechny čtyři jazykové a šest místních systémových testů. Zbylých pět zahrnuje práci s NTFS, TPM, Windows Hello a živou službou KLIPY. Nešlo o úplný test všech modulů BitWave. Klasická edice navíc prošla 45 běžnými testy enginu. Ověření balíčků zahrnovalo přechod z 0.88.0, opravu instalace, podpisy aktualizace, její přenos a obnovu testovací historie.

- Ve třech samostatných bězích každé edice se při simulovaném zobrazení UHD objevil první návrh za 4,43 až 5,09 ms při ručně vypnuté prodlevě. Test zahrnuje vykreslení egui do testovací scény. Neměří skutečný přenos 4K videa, zátěž GPU ani hlasový hovor.
- Při sériovém běhu klasické edice nepřesáhl čas výpočtu u 95 % třípísmenných začátků na CAC 0,41 ms. U 95 % testovacích oprav GECCC nepřesáhl 1,07 ms. Špičková pracovní sada celého procesu se čtyřmi jazykovými testy byla 52,4 MiB. Zahrnuje i testovací data, nelze z ní odvodit paměťovou režii běžící aplikace.
- Protokoly a snímky po opravách jsou v `target/review-0890/checked` a `target/review-0890/classic-checked`. Při porovnání verzí používej právě tyto dvě složky. Starší složky včetně `target/review-0890/final` zachycují stav před opravami.

## Nezávislé hodnocení po opravách

**64 z 80 bodů, průměr 8,00/10.** Reviewer samostatně prohlédl snímky 30–38, zdrojový kód a výsledky testů. Aplikaci živě neobsluhoval. Proti hodnocení 0.88.0 se o bod zlepšilo doplňování a o bod ovládání.

| Kritérium | Body z 10 | Hodnocení |
| --- | ---: | --- |
| Český pravopis a překlepy | 6 | Správná první volba ve 41,7 % a shoda do třetí volby v 51,5 % případů GECCC. |
| Diakritika a gramatika v kontextu | 7 | Samostatná diakritika je silnější než shoda a pádové vazby. U gramatiky zatím záleží na pevných seznamech podmětů a sloves. |
| Doplňování slov a vět | 6 | 20 z 24 připravených scénářů vychází přesně. Bez části rozepsaného slova zůstávají běžná zakončení vět obtížná. |
| Vzhled, čitelnost a rozložení | 9 | Snímek 36 ukazuje pořadí, šipky a Tab i při sdílení. V úzkém prostoru mizí ikona druhu návrhu. |
| Klávesnice, myš a přístupnost | 9 | Na skrytou volbu se už nelze nechtěně přepnout s okamžitým vložením. Testuje se popis pro AccessKit. Nebyl ověřen živý odečet čtečkou. |
| Bezpečnost úprav | 9 | Ochrana kódu, odkazů, jmen a výběru, kontrola aktuálnosti a možnost vrátit úpravy. I opatrné automatické nastavení někdy změní vstup. |
| Soukromí, personalizace a nastavení | 9 | Oddělené předvolby místností a volitelné ukládání. Zapomenutí jednotlivé volby vyžaduje zadat přesný text. |
| Výkon a stabilita | 9 | V kontrolovaných scénářích s konceptem o přibližně 15 tisících znacích byly mediány opakovaných výpočtů pod milisekundou. |

Reviewer doporučuje jako další krok odděleně vyhodnotit chyby při hledání kandidátů, ochranné podmínky a pořadí na liště. Díky samostatné diagnostice neúspěšných oprav lze při další revizi tyto vlivy rozlišovat.
