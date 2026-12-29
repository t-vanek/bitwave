# BitWave 0.81.3 · Fluent Dark

V sestavení pro Windows x64 prošlo 557 různých testů. Opakované běhy ani vykreslení náhledů se do součtu nezapočítávají.

| Oblast | Úspěšné testy | Co se ověřilo |
| --- | ---: | --- |
| Klient | 532 | Běžná sada včetně navigace, chatu, ovládání médií, motivů, ukládání předvoleb a práce s dialogy |
| Instalátor a aktualizační systém | 16 | Běžná sada včetně celého formuláře v okně 445 × 530 v češtině a angličtině |
| Windows a hovory | 5 | Události skrytého okna, tiché přehrávání upozornění a ovládání hovorů při přechodu mezi místnostmi |
| Balíčky | 4 | Podpis aktualizace, přechod z 0.81.1 a oprava instalace, přenos aktualizace a obnova ze zálohy |

Prošly také kontroly formátování a Clippy se zákazem varování. Ze specializovaných testů zůstalo mimo tento běh 35, včetně ověření Windows Hello a dlouhých měření výkonu videa.

## Vizuální kontrola

Z kódu rozhraní vzniklo čtrnáct náhledů se zkušebními daty. Zahrnují úvodní obrazovku s místnostmi i bez nich, malé okno, chat, obě velikosti nastavení, nastavení místnosti, přátele, hledání, stahování, vypnutou záři, motiv Emerald a dvě velikosti instalátoru.

V úzkém seznamu se už pod názvem místnosti nezkracuje nadbytečný údaj o uložení. Instalační tlačítko zůstává viditelné pod rolovacím formulářem i při delší chybové zprávě. Regresní test vykresluje celý formulář a kontroluje polohu i výšku tlačítka.

Další test kontroluje, že navigace, záhlaví a dialog používají jednu texturu záře, při změně fáze animace nevytvářejí novou a při nulové intenzitě ji uvolní. Barvy fotografií a videa se nemění. Dialogy řízené systémem Windows si zachovávají systémový vzhled.

Balíčky byly ověřeny v odděleném profilu. Aktualizaci chrání podpisy BitWave Ed25519 a ML-DSA-65. Instalační soubor EXE nemá podpis Windows Authenticode.
