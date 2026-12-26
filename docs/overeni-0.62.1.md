# BitWave 0.62.1 – specializované testy

**Výsledek**  
Všech 13 testů, které zbývaly z ověření verze 0.62.0, prošlo. Opakované kontroly opravné verze zahrnuly 240 běžných a 23 samostatně spouštěných testů. Celkem prošlo **263 různých testů**. Do počtu se každý název započítal jednou, včetně testu UHD spuštěného v režimech SDR i HDR.

## Co se změnilo

### Zápis veřejných místností do DHT

První běh skončil chybou „Starší nebo duplicitní nabídka“. Při opakování původní verze test prošel. Původní protokol nerozlišoval souběžnou časovou značku od opakovaného načtení již uložených dat.

V `src/net/dht/public_catalog.rs` nyní stejná, předem ověřená nabídka včetně podpisu ukončí opakovaný zápis úspěšně bez změny stránky a doby platnosti. Odlišné údaje vyžadují novější čas. Regresní test `already_published_is_idempotent_without_replacing_newer_occupancy` ověřuje obě podmínky, aktualizaci obsazenosti na devět členů i zachování novějšího stavu. Integrační test používá rostoucí časové značky jako běžný klient, opakuje stejný zápis a kontroluje výsledné čtyři místnosti.

### Dva opravené testy

- V `src/live_tests.rs` se při změně streamu objevilo prázdné oznámení přehrávače ještě před prvním snímkem. Test 1080p na něm dříve skončil chybou. Nyní zpracuje oznámení a do měření počítá pouze skutečné snímky. Kontroly velikosti, FPS, zvuku, náhledu i přeposílání zůstaly zachované.
- Při souběžném běhu běžné sady skončil `restricted_nat_dht_to_quic` na hlášení, že se zápis do DHT zopakuje. Samostatně prošel. V `src/net/nat_tests.rs` teď test připouští jedno automatické opakování klientem s časovým limitem. Nadále vyžaduje potvrzený zápis, následné přečtení druhou stranou i přímou výměnu zprávy přes QUIC. Kód spojení NAT se nezměnil.

### Podmínky prostředí

V omezeném prostředí se dvakrát nepodařilo zachytit veřejnou nabídku v LAN. Stejný test verze 0.62.0 mimo sandbox dvakrát prošel. Ve verzi 0.62.1 také prošel s povoleným multicastem. Zpracování LAN zůstalo beze změny. U testů zachycení se snímalo pouze vlastní okno s ověřeným názvem a PID. Testy zvuku používaly tiché vzorky.

## Přehled zbývajících 13 testů

| Test | Ověřený výsledek |
|---|---|
| `capture_test_window_and_its_audio` | Dva místní náhledy 640 × 360, 1080p, zvuk okna, přeposlání obrazu oběma dalšími členy a přepnutí na 24 FPS. |
| `capture_uhd_window` | Dva místní klienti, 30 sekund 4K následované přepnutím na 1440p. Kontrola rozměrů, barev, náhledu a GPU v SDR i HDR. |
| `measure_full_segment_conversion` | 4 097 uzlů, 128 skupin. Velikost klesla z 15 697 552 na 2 738 752 bajtů, úspora 82,55 %. Po načtení zůstaly identifikátory a koncové uzly grafu stejné. |
| `signed_100k` | 100 000 událostí, 3 124 ověřených skupin, přenos po stránkách, shodné kontrolní hodnoty, načtení a přidání další události. |
| `saved_over_relay_only` | Připojení k uložené místnosti přes veřejný relay iroh s dočasnou identitou. Návštěvník měl vypnuté přímé transporty. |
| `public_stun_only` | STUN získal mapování UDP socketu bez zveřejnění místnosti. |
| `public_bootstrap_only` | Veřejná DHT Mainline poskytla směrovací kontakt bez zápisu místnosti. |
| `split_and_refresh_on_loopback_dht` | Deset izolovaných uzlů, rozdělení stránky katalogu a načtení aktualizované obsazenosti jiným klientem. |
| `discovery_private_saved_and_public_lan_without_approval` | Soukromá místnost zůstala mimo veřejný výpis. Veřejná místnost byla dostupná i po odchodu zakladatele. Obsazenost se změnila z 1 na 2 a zpět na 1. |
| `hardware_av1_color_switch` | Přepínání barevných režimů na hardwarovém AV1 dekodéru. |
| `hardware_av1_large_keyframe_retry` | Velký klíčový snímek 4K v SDR 8 bitů, SDR 10 bitů a HDR 10 bitů. |
| `hardware_av1_rejects_bad_headers_and_recovers` | Dekodér odmítl neplatná testovací data a následně obnovil zpracování platného obrazu. |
| `hardware_av1_with_padding` | Dvanáct snímků v každém z pěti rozlišení od 1920 × 1080 po 3840 × 2160 včetně 2198 × 1236 a 3440 × 1440. |

## Měření živého okna

| Režim | Doba měření po zahřátí | Průměr dekódovaných FPS | Rozsah za jednotlivé sekundy |
|---|---:|---:|---:|
| 1080p | 4 s | 58,75 | neměřeno |
| 1080p po změně na 24 FPS | 3 s | 24,00 | neměřeno |
| 4K SDR 8 bitů | 30 s | 59,60 | 58–60 |
| 4K HDR 10 bitů | 30 s | 59,23 | 54–60 |

V režimu 1080p test zaznamenal 408 zakódovaných snímků, 407 aktualizací obrazu u sledovaného příjemce a 1 982 paketů stereofonního zvuku. Test používá tichou zvukovou smyčku a ověřuje přenos paketů. Poslechovou kvalitu zvuku neměří.

Ve 4K test zaznamenal 1 788 dekódovaných snímků v SDR a 1 777 v HDR. V obou bězích naměřil nulový počet blokujících čekání CPU na GPU fence a nulový počet hlášených přeskočení na obou stranách. Přechod na 2560 × 1440 proběhl v obou režimech. Hranice měřeného intervalu se může lišit o jeden snímek.

Výsledky platí pro syntetické okno a místní klienty na jednom počítači. Při vysokém pohybu, jiné grafické kartě nebo přes internet se výkon může lišit. Test UHD vyžaduje obraz v každé sekundě, správné rozměry a barvu i funkční GPU zpracování. Nezaručuje 60 FPS v každé sekundě.

## Kontrola vydání

Formátování, Clippy se zákazem varování a sestavení Release prošly. `tools/Verify-Release.ps1` ověřil podpis, přípravu aktualizace z 0.62.0 v izolované instalaci, shodu přenosné verze a balíčku Velopack s podepsanou aktualizací, přenos mezi klienty a obnovu v čistém profilu. Před trvalou kompakcí i po ní obnova vrátila 48 záznamů a 52 událostí.

Aktualizace `BitWave.bwupdate` má podpis vydavatele BitWave. Samostatný instalátor a spustitelný soubor nemají podpis Authenticode. Vydání bylo připraveno místně.
