# BitWave Home 0.82.0 – nezávislé hodnocení

**Závěrečný výsledek je 70 z 80 bodů, tedy 8,75 z 10.** Předchozí úvodní obrazovka získala 54 bodů. První verze BitWave Home dosáhla 64 bodů a po úpravách podle připomínek přibylo dalších šest. Každá oblast má stejnou váhu.

## Jak probíhalo hodnocení

Nezávislý reviewer se na implementaci nepodílel a pro první kolo nedostal předchozí známky. Ve dvou kolech posoudil vždy 14 náhledů vykreslených v egui s testovacími daty. Nakonec znovu zkontroloval šest změněných snímků formulářů. Hodnotil okna o velikostech 860 × 626, 1040 × 716 a 1920 × 1080 pixelů. Srovnání se vztahuje pouze na obrazovku před vstupem do místnosti.

| Oblast | 0.81.4 | Home před úpravami | Home po úpravách | Slovní hodnocení výsledku |
|---|---:|---:|---:|---|
| První dojem a vizuální styl | 8 | 9 | 9 | Motiv zvukové vlny dává BitWave vlastní tvář. Hlavní akce jsou snadno rozpoznatelné. |
| Vytvoření místnosti | 8 | 8 | 9 | Historie, heslo a uložení přístupu mají samostatné řádky. Je jasné, ke kterému popisku patří přepínač. |
| Připojení pozvánkou | 6 | 8 | 9 | U běžné pozvánky si uživatel může zkontrolovat cílovou místnost a režim historie. Neúplný kód má vlastní nápovědu. |
| Návrat do uložené místnosti | 7 | 8 | 9 | Při návratu má největší důraz pokračování v konverzaci. U otevřených místností jsou vidět účastníci, hovor a nové zprávy. |
| Soukromí a prevence chyb | 5 | 7 | 9 | Veřejný formulář upozorňuje na viditelnost v místní síti i na internetu. Obě varianty vysvětlují, kdo uvidí historii a že volbu po založení nelze změnit. Sdílení je ve výchozím stavu zapnuté. |
| Navigace a názvosloví | 6 | 7 | 8 | Hledání v aplikaci vyjmenovává typy výsledků. „Jen volné“ a „Dle odezvy“ lépe odlišují filtr od řazení. |
| Menší okno a adaptivní rozložení | 8 | 9 | 9 | I v nejmenším kontrolovaném okně se formulář vejde celý. Tlačítko zůstává na stejném místě u soukromé i veřejné místnosti. Nápověda „Hledat…“ se vejde celá. |
| Čitelnost a vizuální přístupnost | 6 | 8 | 8 | Kontrast hlavních akcí a hierarchie nadpisů jsou dobré. Stavové texty a ikony v seznamu místností jsou drobné. |
| **Celkem** | **54** | **64** | **70** | **Rozdíl oproti 0.81.4 je 16 bodů.** |

## Omezení a další doporučení

Vyhledávání na snímcích používalo prázdný simulovaný výsledek. Z náhledů nelze posoudit připojení ke skutečným účastníkům, reakce na klávesnici ani použití se čtečkou obrazovky. Automatizované testy obsluhy aplikace se do skóre nezapočítávají.

Reviewer doporučil u veřejných místností zvážit vypnuté sdílení historie. Podle dřívější volby uživatele zůstává historie ve výchozím stavu sdílená. Další prostor pro zlepšení vidí ve zjednodušení ikon u uložených místností.
