# Nezávislé hodnocení chatu BitWave 0.80.2

**Fluent Dark získal 7,6 z 10.** Hodnotitel udělil 61 bodů z 80. Všech osm oblastí má stejnou váhu. Deset je nejlepší známka.

Nezávislý hodnotitel se na implementaci nepodílel. Prohlédl si původní koncept a pět statických náhledů vykreslených v egui. Čtyři varianty ukazují Fluent Dark v úzkém okně, v rozložení podle předlohy, v širokém okně a s příchozí fotografií. Emerald posloužil ke srovnání. Rozdělení zpráv podle autora má přednost před původní předlohou.

## Výsledky

| Oblast | Známka | Co funguje a co překáží |
| --- | --- | --- |
| Rozlišení vlastních a přijatých zpráv | 9/10 | Tomáš píše vlevo, Klára a Filip vpravo. Fungují i iniciály a reakce pod obrázkem. V úzkém okně zmizí označení „Ty“ ze seznamu členů a uživatel musí vlastní jméno hledat dole. |
| Věrnost konceptu a vizuální styl | 9/10 | Antracitová plocha, mentolové zvýraznění, čtvercové portréty a pruh výběru drží styl konceptu. Světlejší místa polární záře místy odvádějí pozornost od názvů místností. |
| Vizuální hierarchie | 8/10 | Název místnosti, přechod mezi dny a jména jsou snadno rozpoznatelné. Ve zúženém okně výrazné tlačítko hovoru přitahuje větší pozornost než odeslání zprávy. |
| Typografie a čitelnost | 8/10 | Tučnost dobře odděluje autora od textu. Časy, stav spojení a názvy sekcí jsou malé. Krátké přijaté odpovědi začínají pokaždé na jiném místě. |
| Přizpůsobení šířce okna | 7/10 | Pole zprávy zůstává široké i po zúžení. Zároveň zmizí oba boční panely a ovládání hovoru se přesune. Na širokém monitoru oči při střídání autorů překonávají příliš dlouhou vzdálenost. |
| Multimédia a reakce | 8/10 | Obrázek si zachovává poměr stran a reakce drží stranu autora. Široká přijatá fotografie dosahuje téměř k protějšímu okraji, což oslabuje její vazbu na odesílatele. |
| Navigace a ovládání | 6/10 | Aktivní místnost je dobře označená. Dvě podobné bubliny ztěžují rozlišení místností od soukromých zpráv. Současné „Připojeno“ a „Připojit se“ mohou v malém okně působit jako rozpor. |
| Vizuální přístupnost | 6/10 | Hlavní text dobře vystupuje z tmavé plochy. Aktivní místnost poznáš i podle svislého pruhu. Stav členů ale vyjadřuje převážně barva tečky a řada akcí má pouze ikonu. |

## Doporučení podle dopadu

1. **Rozlišit připojení k místnosti a k hovoru.** V kompaktním režimu použít stav „V místnosti“ a akci „Připojit se k hovoru“. Zřetelně oddělit tlačítko místností od soukromých zpráv.
2. **Zkrátit vzdálenost mezi krátkými zprávami.** Na širokém monitoru porovnat současný limit 1 080 bodů s užším vycentrovaným sloupcem. Zachovat vlastní zprávy vlevo a přijaté vpravo. Vyzkoušet také delší víceřádkové zprávy.
3. **Zlepšit čitelnost vedlejších údajů.** Zvětšit časy a stavové texty, doplnit k barvě dostupnosti další rozpoznávací znak a u nejednoznačných akcí zvážit krátké popisky.

Tato doporučení popisují náměty pro další iteraci. Statické náhledy neprokazují ovladatelnost klávesnicí, podporu čteček obrazovky, přesné kontrastní poměry ani odezvu při práci s aplikací. Známka za přístupnost se týká pouze viditelných prvků.
