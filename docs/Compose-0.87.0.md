# BitWave 0.87.0 · České návrhy bez AI

V **Nastavení → Chat a zprávy → Našeptávač** lze zvolit základní nebo chytrý režim. Výchozí chytrý režim zobrazí až tři návrhy po 120 ms klidu. Počet lze nastavit od jednoho do tří a prodlevu od 0 do 400 ms.

| Co vyzkoušet | Očekávaný výsledek |
| --- | --- |
| Napsat „Pošlu ti“ a mezeru | V nabídce jsou pozvánku, odkaz a soubor. |
| Napsat „Pošlu ti“ bez mezery, vybrat druhou větu šipkou dolů, stisknout Ctrl + → | Editor doplní „odkaz“. Zbytek „do chatu.“ stále čeká na potvrzení. |
| Napsat „Dobra rada“ a „Dalsi rada sedadel“ | Našeptávač nabídne „Dobrá rada“ a „Další řada sedadel“. |
| Napsat „Deti si hrali“ | Návrh „Děti si hrály“ vyžaduje potvrzení. Tab ho přijme, Ctrl + Z obnoví původní znění. |
| Stisknout Esc nebo pokračovat v psaní | Nepotvrzená část se do zprávy nevloží. |
| Uložit zkratku „zch“ pro „Za chvíli jsem zpátky.“ | Po napsání celé zkratky lze frázi vložit klávesou Tab v kterémkoli chatu v chytrém režimu. |

## Soukromí

Našeptávač hledá ve slovníku a v přibalených obratech. Pořadí zohledňuje četnosti a návaznosti slov. Česká gramatika pokrývá vybrané konstrukce. Návrhy se nevytvářejí z historie chatů, nevyžadují internet a žádný jazykový model se nestahuje.

Personalizace je ve výchozím stavu vypnutá. Po zapnutí se pořadí mění podle přijetí a skrytí konkrétních návrhů. V odděleném režimu se do počítadel nezapojují dočasné místnosti ani soukromé zprávy. Společný režim má vlastní sadu počítadel pro všechny chaty. Vypnutí zachová předvolby. Tlačítko pro smazání odstraní počítadla v obou režimech. Ručně zadané zkratky zůstávají společné, každou lze odebrat zvlášť.

Soubor `compose.dpapi` v chráněném profilu obsahuje nejvýše 2 048 počítadel s odvozenými identifikátory a 64 ručně uložených zkratek. Texty zpráv do něj nevstupují. Vlastní slovník zůstává v `spelling.dpapi`.

## Ověření

V každé edici prošlo 346 testů aplikace, vzhledu a chráněného profilu, šest oddělených testů Windows a jeden test českého korpusu. Běh zahrnul popisek návrhu ve stromu přístupnosti, rychlé psaní, prodlevu, zrušení, Unicode, opravy, změnu místnosti, přenos preferencí po restartu a ochranu před poškozeným souborem. Samostatně prošlo 45 testů instalátoru a čtyři kontroly vydání včetně přechodu z 0.86.2 a obnovy. Šlo o výběr testů. Živý přístup ke KLIPY, interaktivní Windows Hello, testy TPM a vytváření pevného odkazu NTFS v tomto běhu nebyly součástí ověření.

### Český vzorek

Pro měření se použily soubory test a dev verze r2.15 z [UD Czech CAC](https://universaldependencies.org/treebanks/cs_cac/) od Barbory Hladké a Daniela Zemana, [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). Do distribuce nevstupují. Zdroje jsou [test](https://github.com/UniversalDependencies/UD_Czech-CAC/blob/r2.15/cs_cac-ud-test.conllu) a [dev](https://github.com/UniversalDependencies/UD_Czech-CAC/blob/r2.15/cs_cac-ud-dev.conllu). Pro opakování ulož soubory jako `target/cs_cac-ud-test-r2.15.conllu` a `target/cs_cac-ud-dev-r2.15.conllu` a spusť `cargo test --locked --release --bin bitwave independent_czech_cac -- --ignored --nocapture`.

| Zkouška | Výsledek |
| --- | --- |
| Rozsah | 1 231 vět, 18 779 výskytů slov |
| Slova o alespoň dvou písmenech označená ke kontrole | 267 z 16 831 |
| Automatické změny původních slov po mezeře při zapnutých automatických opravách | 0 z 16 831 po úpravě pravidla četnosti, původně 5 |
| Obnovení uměle odstraněné diakritiky malých slov, první návrh slovníku | 7 800 z 9 626 (81,0 %) |
| Stejná zkouška v prvních třech návrzích | 8 484 z 9 626 (88,1 %) |
| Původní slovo mezi návrhy po třech písmenech bez kontextu pro malá slova délky alespoň pět | 1 661 z 11 000 (15,1 %) |

Jde o výskyty v psaných textech. Vzorek posloužil při zpřísnění pravidla automatických oprav, takže následný výsledek měří regresi na témže materiálu. Gramatiku ověřují také konkrétní testovací věty. Výsledky nelze přenést na veškerou češtinu ani na úspěšnost předvídání vět v živém chatu.

### Odezva

| Zahřátá kontrola konceptu s přibližně 15 000 znaky | Klasická edice | Edice MSIX |
| --- | --- | --- |
| Slovo „neskutečn“ | 0,249 ms | 0,249 ms |
| Pokračování „Pošlu ti pozvánku hn“ | 0,204 ms | 0,201 ms |
| Překlep „pozvnaku“ | 0,232 ms | 0,231 ms |
| První viditelný návrh v testu při nulové prodlevě | 4,97 ms | 4,58 ms |

První tři řádky uvádějí medián výpočtu po zahřátí. Čtvrtý řádek uvádí jeden běh testu rozhraní egui s rozlišením 3 840 × 2 160 a náhradní texturou sdílené obrazovky. Test nezahrnoval živé kódování videa ani fyzický displej. Špičková pracovní sada samostatných testovacích procesů byla 22,47 MiB u slovníku a 27,67 MiB u doplňování dlouhého konceptu. Rozdíl není přímým měřením celkové spotřeby aplikace. VRAM ani hlasový výstup čtečky se neměřily.
