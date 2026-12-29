# Nezávislé hodnocení BitWave 0.81.0 – Fluent Dark 2.0

**Výsledek je 69 z 80 bodů, tedy 8,625 z 10.** Oproti [BitWave 0.80.2](ui-review-0.80.2.md) přibylo osm bodů. Nejvíc se posunula vizuální přístupnost, ze 6 na 9. Ve všech osmi oblastech má známka stejnou váhu a 10 je nejlepší možný výsledek.

Nezávislý reviewer se na vývoji nepodílel. Před prvním hodnocením nedostal předchozí známky. Použil původní předlohu a 15 náhledů z egui. Vlastní zprávy mají podle zadání být vlevo a zprávy ostatních vpravo, i když původní předloha měla všechny vlevo. Emerald slouží jen pro srovnání.

## Srovnání a slovní hodnocení

| Kritérium | 0.80.2 | 0.81.0 | Hodnocení výsledku |
| --- | ---: | ---: | --- |
| Rozlišení vlastních a přijatých zpráv | 9 | 9 | Tomáš je vlevo, Klára a Filip vpravo. U dlouhé zprávy začíná jméno nad prvním slovem a s portrétem ho spojuje linka. Mezi krátkou a dlouhou odpovědí se mění pořadí jména a času. |
| Věrnost konceptu a vizuální styl | 9 | 9 | Prosvětlený seznam místností, hranaté portréty a tmavá plocha bez bublin odpovídají předloze. Banner je užší a portréty v náhledech působí měkčeji. |
| Vizuální hierarchie | 8 | 8 | Název místnosti, označení výběru a tlačítko odeslání dobře vedou oči. Údaj o počtu volajících se v širokém okně opakuje na několika místech. |
| Typografie a čitelnost | 8 | 8 | Řezy písma odlišují autora od obsahu. Delší zprávy se přirozeně zalamují a „Aa Čš“ ukazuje velikost písma i v malém okně. Časy a stav pod názvem místnosti jsou drobné. |
| Přizpůsobení šířce okna | 7 | 9 | Chat zůstává čitelný od 860 do 1 920 bodů. V nejmenším okně je plná ukázka písma až po posunutí, na které odkazuje patička. U kompaktního chatu je málo místa mezi poslední zprávou a editorem. |
| Multimédia a reakce | 8 | 9 | Obrázek drží proporce, reakce sledují autora a vlastní reakce má i zatržítko. U obrázku chybí trvale viditelné vodítko pro zvětšení. |
| Navigace a ovládání | 6 | 8 | Sekce mají čitelné názvy, šipka k místnostem je výraznější a karta člena spojuje hlasitost s profilem. Při hovoru jsou mikrofon i poslech v obou dolních rozích. V rozbalené navigaci se opakuje vstup do nastavení. |
| Vizuální přístupnost | 6 | 9 | Výběr místnosti, ztlumení a vlastní reakci lze poznat i bez barvy. Stav „Bez měření“ je čitelný. Některé obrysy tlačítek a prázdné části posuvníků mají slabší kontrast. |
| **Součet** | **61** | **69** | **Zlepšení o 1,0 bodu z 10.** |

## Co se změnilo po prvním kole

První hodnocení této verze vyšlo na 66 bodů. Po něm vývojáři přesunuli jméno nad začátek dlouhé odpovědi, doplnili zatržítko vlastní reakce a zvýraznili navigaci i informace o kvalitě spojení. V nízkém okně se nyní ukázka velikosti písma vejde do řádku s posuvníkem. Na větší náhled odkazuje patička. Tentýž reviewer znovu načetl celou aktualizovanou sadu náhledů. Přidal po bodu za přizpůsobení šířce, multimédia a vizuální přístupnost.

## Doporučení pro další iteraci

1. Sjednotit pořadí jména a času u krátkých a dlouhých přijatých zpráv. U delších textů zachovat jméno nad začátkem odstavce.
2. Zjednodušit stavové údaje při hovoru a určit jedno hlavní místo pro jeho ovládání. Zachovat dostupnost po přepnutí do jiného chatu.
3. Zvětšit drobná časová razítka a zesílit kontrast vedlejších tlačítek a nevyplněných částí posuvníků.

## Rozsah hodnocení

Podkladem byly statické náhledy rozložení, příchozího obrázku, víceřádkové zprávy, navigace, členů, hovoru a nastavení. Hodnocení neověřuje rychlost, plynulost animací, klávesový fokus, chování čteček obrazovky, soulad s normami přístupnosti ani kvalitu reálného spojení. Ověření interakcí je součástí [samostatných testů](overeni-0.81.0.md).
