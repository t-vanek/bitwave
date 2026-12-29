# Ověření BitWave 0.81.0 pro Windows x64

Navazující [ověření BitWave 0.81.1](overeni-0.81.1.md) zahrnuje všech 34 původně vynechaných testů, opravu ukládání a dodatečná měření sdílení obrazu ve 4K.

## Rozhraní Fluent Dark 2.0

- Test geometrie prochází každou šířku od 860 do 1 920 logických bodů se sbalenou i rozbalenou navigací, s panelem členů i bez něj. Kontroluje umístění a vzájemné překrytí prvků v záhlaví. Samostatný test přepíná panel hovoru, ověřuje zachování rozepsané zprávy a návrat k uživatelské volbě rozložení.
- Testy simulují otevření názvů sekcí přes logo bez tažení okna, přechod mezi Přáteli a Soukromými zprávami, zavírání přes Esc, rozbalení v malém okně a cestu k náhledu písma a zpět.
- U chatu se ověřuje poloha krátkých i víceřádkových zpráv, jejich jmen a času. Dlouhý přijatý odstavec má pravý okraj u cizího avataru a všechny řádky začínají pod jménem odesílatele. Testy akcí na seskupených zprávách zahrnují Fluent Dark i Emerald.
- Karta člena rozlišuje ověřenou identitu od čísla účastníka. Test posunul ovladač hlasitosti, ověřil změnu pouze u vybraného profilu a poté vyměnil identitu. Další testy kontrolují seznam před vstupem do hovoru, časovač a otevření podrobností sítě se známými i chybějícími údaji.
- Nastavení intenzity Acrylic přežije uložení a načtení. Staré nastavení bez tohoto pole použije 80 %. Při nastavení 0 % nevzniká textura pozadí. Při zapnutém efektu využívají titulek i navigace stejnou texturu.
- Pro hodnocení vzniklo 15 statických náhledů z vykreslování egui s testovacími daty. Fotografie a banner z dodané předlohy slouží pouze v testovacích scénářích. Scénář hovoru použil ztišený výstup a neotevřel mikrofon. Neměl připojeného skutečného protějška, takže panel správně uvádí „Bez měření“. Generátor ukázek ani fotografie nejsou součástí programu.

## Technické kontroly

Prošlo **529 testů klienta, enginu a vydání**. Zvlášť prošlo 10 testů webového projektu. Počty zahrnují každý test z finální sady jednou, bez opakovaných vývojových běhů.

| Sada | Prošlo | Selhalo |
| --- | ---: | ---: |
| Klient BitWave | 505 | 0 |
| Aktualizační engine | 15 | 0 |
| Dodatečné testy Windows a zvuku | 5 | 0 |
| Ověření vydání | 4 | 0 |
| Web | 10 | 0 |
| **Celkem** | **539** | **0** |

Z běžného běhu bylo vynecháno 42 testů klienta a jeden test enginu. Devět z nich proběhlo samostatně. Zbylých **34 volitelných testů** spuštěno nebylo. Tato verze tak nemá nový výsledek dlouhého zátěžového testu 4K HDR ani osobního ověření Windows Hello.

Kontrola formátování, Clippy se zákazem varování, kontrola změn pomocí Git a sestavení všech binárních souborů v režimu release uspěly.

## Vydání pro Windows

V odděleném profilu prošlo ověření podepsané aktualizace BitWave Update Engine, přechod z 0.80.2 na 0.81.0, oprava instalace, předání aktualizace a obnova historie. Kontrolní součty SHA-256 souhlasí s ověřenými výstupy. Soubor BitWave-win-Setup.exe nemá podpis Windows Authenticode. Balíčky vznikly místně. Do běžného profilu se nic neinstalovalo a vydání nebylo zveřejněno.

[Nezávislé hodnocení Fluent Dark 2.0](ui-review-0.81.0.md) popisuje výsledky a limity vizuálního posouzení.
