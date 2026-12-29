# BitWave 0.83.0 · Ověření přizpůsobení místností

Sestavení pro Windows x64 prošlo kontrolou formátování a Clippy se zákazem varování. Testy používaly dočasné profily a zkušební identity.

## Výsledky

| Oblast | Úspěšné testy |
| --- | ---: |
| Klient | 548 |
| Aktualizační engine | 16 |
| Doplňkové testy Windows, úložiště, DHT a lokální sítě | 9 |
| Podepsané balíčky a obnova | 4 |
| **Celkem bez opakovaných běhů** | **577** |

V jednom běhu vypršel třicetisekundový limit při propojování deseti klientů. Současně se sestavoval nový testovací program. Příčina se nepotvrdila. Pět opakování samostatného testu trvalo 1,26 až 1,30 sekundy na běh. Test prošel i v závěrečné kompletní sadě. Časový limit zůstal stejný. Zbývajících 31 specializovaných testů se nespouštělo. Patří mezi ně testy skutečného Windows Hello, zátěže GPU, přenosu 20 GiB a veřejných služeb.

## Chování místnosti

- Test se třemi účastníky ověřil přenos podepsaného banneru od zakladatele a následné předání pozdějšímu příchozímu po odchodu zakladatele.
- U veřejné, soukromé a heslem chráněné místnosti se kontroloval původ pravidel, odmítnutí poškozeného podpisu, odebrání práv a odmítnutí starého oprávnění. Při odebrání práva na sdílení skončil aktivní přenos u obou klientů.
- U místnosti bez prokazatelného vlastníka nepřidělí klient roli prvnímu příchozímu. Test rozhraní ověřil, že příprava nové místnosti ponechá původní připojenou a nepoužije starou pozvánku.
- Při simulaci chyby disku číslo 112 se změnila práva v paměti, předchozí soubor zůstal čitelný a opakovaný zápis uspěl. Neuloženou vlastní změnu klient nepublikoval. Pokud klient skončí před úspěšným zápisem, potřebuje po restartu znovu získat poslední pravidla od člena s aktuální kopií.
- Změna hesla s původním vlastníkem zachovala vzhled a staré záznamy neprošly ověřením v nové epoše. Při změně vlastníka dostane místnost výchozí pravidla a vzhled.
- Kontrola přenosné verze obnovila do čistého profilu zálohu formátu 4 i zálohu formátu 5 s nastavením místnosti a trvale komprimovanou skupinou podpisů. Po dalším spuštění souhlasil otisk všech 48 záznamů a 52 událostí v obou případech. Oprava historie z druhé lokální relace přes QUIC prošla samostatně.

## Rozhraní a média

Klikací test ověřil rozepsání názvu, zahození návrhu a potvrzení podepsané změny. Ze zkušebních dat vznikly náhledy editoru a karty místnosti při rozměrech 860 × 626 a 1040 × 716. Obrázky na ukázkách jsou zkušební data. Kontroly pokryly také zpracování obrázků, neúplných souborů WAV a hlasitosti upozornění. Ruční poslech vlastních klipů ani kontrola na druhém fyzickém počítači neproběhly.

## Vydání

BitWave Update Engine ověřil podepsanou aktualizaci, její přenos mezi klienty, přechod z 0.82.0 a opravu instalace. Balíčky jsou v `target/custom830/final`. Soubor `SHA256SUMS.txt` obsahuje kontrolní součty. Instalátor nemá podpis Windows Authenticode. Nic se nezveřejnilo ani nenainstalovalo do běžného profilu.
