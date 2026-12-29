# BitWave 0.75.0 pro Windows x64

## Ruční ukončení sdílení souborů

Ověření proběhlo mezi klienty s oddělenými identitami na jednom počítači přes místní spojení QUIC. Pro testy se použily dočasné profily a testovací soubory.

| Scénář | Ověřený výsledek |
| --- | --- |
| Oprávnění | Tlačítko se nabízí pouze u vlastní aktivní nabídky. Aplikační rozhraní odmítlo pokus jiného člena ukončit sdílení a soubor zůstal dostupný. |
| Přerušení přenosu | Po přijetí posledního krátkého bloku se zapisující klient pozastavil. Po obdržení změny sám ukončil stahování a pod zvoleným cílovým názvem soubor nezpřístupnil. |
| Kopie u dalších členů | Klienti odstranili záznamy pro nabízení originálu i stažené kopie. Obsah obou souborů na disku se nezměnil. |
| Odchod odesílatele | Nový účastník získal od druhého člena historii s ukončenou nabídkou. Původní odkaz ke stažení nefungoval. Jiný odkaz na tentýž soubor dál fungoval i bez odesílatele. |
| Úpravy na více zařízeních | Tři změny popisku vytvořené bez znalosti ukončení sdílení nabídku neobnovily. Ověřená změna v Merkle DAG zastavila čtení i před přijetím odpovídajícího textu. |
| Návrat k historii | Po uložení a načtení archivu zůstala zpráva připnutá a bez odkazu. Další editace textu neobnovila sdílení. |
| Soukromá zpráva | Test rozhraní ověřil tlačítka pro návrat a potvrzení i zachování rozepsané zprávy. Druhý klient přijal změnu a pozdější smazání zprávy. |

## Kontroly vydání

- Běžná sada zahrnovala 434 testů klienta a 15 testů aktualizačního enginu. Samostatně proběhl test místního přepínače sdílení.
- Tři testy přerušení přenosu, synchronizace kopií a souběžných úprav prošly každý desetkrát v samostatných bězích.
- Prošly kontrola formátu, Clippy pro všechny cíle a sestavení pro vydání. Ověření balíčků zahrnovalo kontrolu podpisu, přechod z 0.74.0 a opravu instalace, předání aktualizace mezi klienty a obnovu historie.

## Omezení

Odpojená zařízení mohou nabídku poskytovat do přijetí změny nebo do vypršení platnosti. Klient nemaže uložené kopie ani částečně přijatá data. Ověření nepokrývalo přenosy mezi různými fyzickými počítači ani přes internet. Zátěžový test s 20 GiB nebyl pro tuto verzi opakován.
