# BitWave 0.80.1 pro Windows x64

## Fluent Dark

| Zkouška | Výsledek |
| --- | --- |
| Sloupce a ovládání chatu | Pro všechny celočíselné šířky 860 až 1 920 bodů prošla kontrola záhlaví bez překryvů. Test kombinuje otevřené a sbalené místnosti, viditelný i skrytý panel členů a stav s nepřečtenými zprávami i bez nich. |
| Svislá navigace | Simulovaná kliknutí ověřila hlavní sekce při šířkách panelu 56 a 264 bodů. Tlačítko telefonu přepíná panel členů. |
| Seznam členů | Ovládání hovoru zůstalo viditelné i v malém vysunutém panelu a při plném seznamu členů. |
| Zachování rozepsané zprávy | Po zavření panelu se ovládání přesunulo do dolní lišty. Po otevření přes telefon a přechodu do nastavení místnosti zůstala rozepsaná zpráva v chatu. |
| Ztlumený hovor | Samostatný test připojil hovor přes tlačítko ve Fluent Dark, otevřel druhou místnost a z ní zavěsil původní hovor. Obě místnosti zůstaly připojené. Mikrofon zůstal vypnutý. |
| Rozložení zpráv | Test potvrdil zarovnání vlastních i přijatých zpráv na společný levý okraj a přítomnost času vedle jména. |
| Efekt Acrylic | Vykreslení záhlaví i seznamu místností ve třech po sobě jdoucích snímcích nahrálo jednu společnou texturu 208 × 672. Jde o průsvitnou vrstvu nad vlastním pozadím v aplikaci. |
| Předvolby | Prošlo přepínání motivů a písma v minimálním okně i načtení staršího souboru. Fluent Dark je výchozí pro nové profily. Stávající uložený motiv má přednost. |

## Kontroly vydání

- Běžné testy klienta (491) a aktualizačního enginu (15) prošly. Uspělo i pět samostatných testů Windows a zvuku a čtyři kontroly vydání. Celkem prošlo 515 různých testů.
- Formátování, Clippy se zákazem varování pro všechny cíle a sestavení programů v režimu release prošly.
- BitWave Update Engine ověřil podpis balíčku. Na dočasném profilu prošel přechod z 0.80.0, oprava instalace, předání aktualizace a obnova historie. Kontrola vydání porovnala také obsah přenosného ZIPu a instalátoru se sestavenými soubory.
- Kontrolní součty jsou v souboru SHA256SUMS.txt. Instalátor nemá podpis Windows Authenticode.

## Rozsah ověření

Náhledy vznikly softwarovým vykreslením výstupu egui včetně oken 860 × 626, 1 058 × 662 a 1 440 × 816 bodů. V ukázkovém chatu posloužily fotografie a banner z dodaného konceptu jako vstupní data pro test. Testovací obsah a soubor s konceptem nejsou součástí programu. Ovládání na fyzických monitorech při různých nastaveních DPI nebylo vyzkoušeno.

Zbývajících 34 volitelných testů nebylo spuštěno. Patří mezi ně například dlouhodobá zátěž GPU, přenos 20 GiB, síťové testy s veřejnými službami a testy TPM nebo Windows Hello. Vydání nebylo instalováno do běžného profilu ani zveřejněno.
