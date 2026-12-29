# BitWave 0.80.0 pro Windows x64

## Vzhled a navigace

| Scénář | Ověřený výsledek |
| --- | --- |
| Motivy | U všech pěti motivů prošla kontrola kontrastu na panelu, ve výběru a na kartě. Test zahrnoval výchozí zvýraznění a čtyři vlastní barvy. |
| Nastavení | Simulovaná kliknutí změnila motiv, písmo, vlastní zvýraznění, lištu a pruh oblíbených. Po novém načtení profilu se změny zachovaly včetně původní hlasitosti a sbaleného seznamu místností ze staršího souboru. |
| Malé okno | Při 860 × 626 bodech se za běhu přepínalo písmo a motiv s aktivní titulkovou lištou. Stránky Motiv a písmo, Navigace a Chat oddělují související volby. |
| Ovládání okna | Testy ověřily prostor pro titulek, přepnutí na systémovou lištu, polohu ovládacích prvků a oblasti změny velikosti v logických bodech. |
| Rychlé hledání | Šipky změnily výběr, dotaz bez diakritiky otevřel Stahování přes Enter a Esc zavřel dialog bez ztráty rozepsané zprávy. Zamčení aplikace dialog zavřelo. Zkratka Ctrl + K neotevřela hledání při zamčení ani nad nastavením. |
| Nedávné místnosti | Hledání pracuje s nejvýše osmi identifikátory. Testy ověřily zohlednění aktuálně dostupných místností, pořadí při stejné shodě a zacházení se změnou aktivní místnosti. |
| Oblíbené | Přetažení ikony změnilo pořadí bez vstupu do chatu. Testy ověřily oddělené ukládání pořadí od historie návštěv, zachování seznamu místností při chybě čtení i vypnutí pruhu. |
| Hovor na pozadí | Samostatné testy s tichým výstupem ověřily vazbu ovládání na původní místnost a blokování Push to Talk při ztlumení soukromého hovoru. |

## Kontroly vydání

- Běžné testy prošly pro klienta (485) a aktualizační engine (15). Samostatně prošly čtyři testy Windows a zvuku a čtyři testy vydání. Celkem uspělo 508 různých testů.
- Formátování, Clippy pro všechny cíle se zákazem varování a sestavení všech programů v režimu release prošly.
- BitWave Update Engine ověřil podpis balíčku. Na dočasném profilu prošel přechod z 0.79.0, oprava instalace, přenos aktualizace a obnova historie. Kontrola vydání porovnala také obsah přenosného ZIPu a instalátoru se sestavenými soubory.
- Kontrolní součty vydání jsou v souboru SHA256SUMS.txt. Instalátor nemá podpis Windows Authenticode.

## Rozsah ověření

Náhledy úvodní obrazovky, chatu, nastavení a hledání vznikly softwarovým vykreslením výstupu egui s ukázkovými daty včetně oken 860 × 626 a 1 440 × 816 bodů. Vizuální kontrola zahrnovala všech pět motivů a vlastní barvu. Na živé ploše Windows zbývá ověřit přetahování a přichytávání okna, chování při zavření do oznamovací oblasti a přechod mezi monitory s různým DPI.

Zbývajících 34 volitelných testů nebylo spuštěno. Patří mezi ně například dlouhodobá zátěž GPU, přenos 20 GiB, síťové testy s veřejnými službami a testy TPM nebo Windows Hello. Vydání nebylo instalováno do běžného profilu ani zveřejněno.
