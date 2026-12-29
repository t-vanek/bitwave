# BitWave 0.80.2 pro Windows x64

## Rozložení chatu

- Vlastní zprávy se v chatu a historii zobrazují vlevo a přijaté vpravo. U Fluent Dark prošlo ověření polohy textu, jména a času na obou stranách.
- Ve Fluent Dark a Emerald testy simulovaly najetí a kliknutí u seskupených zpráv. Ověřily reakci, odpověď, připnutí, úpravu a smazání vlastní zprávy i zákaz úprav v historii otevřené pro čtení.
- Test soukromého chatu se stejnou přezdívkou obou stran ověřil polohu textu a času vzhledem k oddělovači dne.
- Pět náhledů výstupu egui zahrnovalo obrázek a reakci na obou stranách, malé i široké okno a motiv s bublinami. Fotografie a banner z dodaného konceptu sloužily pouze pro dočasnou ukázku.

## Technické kontroly

Prošlo 493 běžných testů klienta, 15 testů aktualizačního enginu, 5 zvláštních testů se systémem Windows a zvukem a 4 testy vydání. Celkem jde o 517 testů desktopové aplikace a vydání. Dalších 34 volitelných testů zůstalo vynecháno. Zvlášť prošlo 10 testů webového projektu. Kontrola formátování, Clippy se zákazem varování a sestavení klienta v režimu release uspěly.

Ověření vydání na dočasném profilu zahrnulo podpis balíčku BitWave Update Engine, přechod z 0.80.1, opravu instalace, předání aktualizace a obnovu historie. Kontrolní součty v SHA256SUMS.txt odpovídají výstupům. Instalátor nemá podpis Windows Authenticode. Vydání nebylo instalováno do běžného profilu ani zveřejněno.

Samostatné [nezávislé hodnocení rozhraní](ui-review-0.80.2.md) popisuje srozumitelnost a vizuální přístupnost chatu.
