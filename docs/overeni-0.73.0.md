# BitWave 0.73.0 pro Windows x64

## Stahování z více zdrojů

Přenosy proběhly mezi samostatnými klienty na jednom počítači. Klienti měli různé identity, používali oddělenou testovací složku pro data aplikace a komunikovali přes místní spojení QUIC. Naměřené doby nelze převést na rychlost přes internet nebo přes relay.

| Scénář | Ověřený výsledek |
| --- | --- |
| Čtyři klienti, odchod autora | Příjemce po odchodu autora získal správné bloky od dvou různých členů. Jeden měl pouze první čtyři bloky, druhý měl dokončený soubor. |
| Odpojení během přenosu | Po přijetí tří bloků test odpojil autora. Klient dokončil stahování ze zbývající kopie bez nového výběru cíle. |
| Rozpracovaná příloha | Další klient získal ověřená data i od příjemce, který ještě zapisoval do pracovního souboru. Po uzavření souboru původní čtecí oprávnění zaniklo. |
| Poškození kopie | Příjemce dokončil soubor ze zdravého zdroje. Po zamčení jediného zdravého zdroje aplikace chybná data pod cílovým názvem neuložila. |
| Vypnutí sdílení | Samostatný proces ověřil, že se po vypnutí přestane nabízet už stažený soubor a po opětovném zapnutí je znovu dostupný. |
| Omezená historie | V místnosti s volbou „Jen zprávy od připojení“ nedokázal třetí klient stáhnout od příjemce dříve přijatý soubor. |

## Zátěžový test

Soubor měl 21 474 836 619 bajtů (20 GiB a 139 bajtů). Test pozastavil zápis u prvního příjemce po stažení 1 GiB. Druhý příjemce stahoval od něj i od autora. Test u obou příjemců vyžaduje ověřené bloky ze dvou různých spojení. Poté autor opustil místnost a test smazal původní soubor. První příjemce mohl zbývajících 19 GiB a 139 bajtů získat jen od druhého příjemce.

| Fáze | Doba |
| --- | ---: |
| Příprava zdroje | 18,89 s |
| Stažení z obou zdrojů | 106,42 s |
| Dokončení první kopie po odpojení autora | 94,65 s |

Při uložení se ověřuje velikost každého bloku, jeho SHA-256 a celkový otisk ze zprávy. Test navíc porovnal kontrolní data u hranic 4, 8 a 16 GiB a na začátku a konci souboru. Během prvního přenosu souběžně běželo sestavení aplikace a další testy.

## Rozsah kontrol

- Klient prošel 421 běžnými testy a aktualizační engine dalšími 15.
- Samostatně prošly testy velkého přenosu a přepínače sdílení. Ověření vydání zahrnovalo podpis, přechod z 0.72.0 a opravu instalace, předání aktualizace mezi klienty a obnovu historie.
- Prošly kontroly formátování a Clippy pro všechny cíle s chybou při každém varování.
- Skutečný přenos 100 GiB, měření na různých počítačích a stahování přes internet v tomto testu neproběhly. Limit 100 GiB pokrývají kontroly číslování bloků a vytvoření cíle bez předběžné alokace celého souboru.
