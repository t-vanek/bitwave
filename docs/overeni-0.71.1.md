# BitWave 0.71.1 pro Windows x64

Testování proběhlo 27. prosince 2026 na AMD Radeon RX 7900 XTX. Opravená knihovna BitWave.Media.dll má SHA-256 `5aabd7381a55f6b4cbaaabe42db576e6e2cc90d50fd5907ad2d72b60f2ff09b6`.

## Obnova při ztrátě zařízení

Původní zkouška v 0.71.0 pouze odpojila zdravé zařízení. Nový test pomocí [ID3D12Device5::RemoveDevice](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device5-removedevice) označí za ztracené zařízení testovacího procesu se spuštěnými frontami kódování i dekódování. Test ověřuje chybu vrácenou rozhraním DirectX 12, zrušení starých čekání a textur, vytvoření nového zařízení a úspěšné zpracování klíčového snímku 4K HDR. Ve všech zkouškách se vrátil kód `0x887A0005` (DXGI_ERROR_DEVICE_REMOVED). Systémový ovladač nebyl násilně resetován. Vliv plošného výpadku ovladače na další aplikace, monitory a vstupní rozhraní Windows zůstává neověřený.

První zkouška s oknem selhala při posledním volání `Surface::present`. Pád přišel mezi aktualizací rozhraní a zobrazením snímku. BitWave teď při rozpoznané chybě vykreslení a současně potvrzené ztrátě GPU zahodí původní vykreslovací prostředky a vytvoří okno znovu ve stejném procesu. Jiné paniky dále předává. Ochrana proti opakování umožní nejvýše dvě obnovy za minutu. Testovací výstup na standardním chybovém kanálu může i při úspěšné obnově uvést zachycenou chybu vykreslení.

Po opravě prošla samostatná zkouška okna a čtyři nezávislé zkoušky při aktivním místním sdílení. V každé místnosti zůstalo původní spojení, prezentující i rozepsaná zpráva. Test před ztrátou i po obnově čekal na 12 nových přijatých snímků 3840 × 2160 v desetibitovém HDR. Zachytával pouze řízené testovací okno podle názvu a ID procesu. Čas celého průchodu včetně založení místnosti a ukončení okna byl 1,47 až 2,83 sekundy. Tento čas nelze vydávat za délku přerušení obrazu.

Při obnově se kontroluje původní zdroj, oprávnění, zamčení relace a přítomnost dalších členů. Při souběžné ztrátě GPU a připojení nebo při nepřítomnosti všech ostatních členů se sdílení zastaví. Rozpracovaná žádost o sdílení se zruší. Stará odpověď o možnostech adaptéru nemůže dokončit nové vyjednávání. Oprava zachovává volby oznámení, stav v oznamovací oblasti a ztlumení mikrofonu. Push to Talk po výměně okna vyžaduje nové stisknutí. Živý mikrofon ani fyzický HDR monitor nebyly součástí tohoto testu.

## Dlouhý test AV1

Každý průchod používá 900 sekund SDR a 900 sekund HDR, při 4K, 60 FPS a cíli 45 Mb/s. Zahřátí a následné měření paměti se do těchto intervalů nepočítá. Jde o čas od vstupu syntetického obrazu do dokončení dekódované textury na stejném počítači. Nezahrnuje internet, zachytávání skutečné hry ani fyzické zobrazení.

| Verze a obraz | Vstupy / dekódováno z 54 000 | FPS za sekundu | Latence P95 | Interval P99 / maximum | Nad 25 ms | VRAM před / maximum / po |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 0.71.0 SDR | 53 999 / 53 999 | 58–62 | 11,77 ms | 18,83 / 36,53 ms | 71 | 10 / 420 / 11 MiB |
| 0.71.0 HDR | 54 000 / 54 000 | 60–60 | 10,49 ms | 17,79 / 18,85 ms | 0 | 10 / 838 / 11 MiB |
| 0.71.1 SDR | 54 000 / 54 000 | 60–60 | 11,67 ms | 18,75 / 21,56 ms | 0 | 10 / 398 / 11 MiB |
| 0.71.1 HDR | 54 000 / 54 000 | 60–60 | 10,49 ms | 17,81 / 18,55 ms | 0 | 10 / 838 / 11 MiB |

V konečném měření od 18:21:03 do 18:51:09 obsahoval soubor JSON 1 800 sekundových vzorků. Každý uvádí 60 dekódovaných snímků. V SDR i HDR se průměrná VRAM v první a poslední minutě shodovala, 398,49 MiB v SDR a 837,74 MiB v HDR. Po zklidnění se v obou případech vrátila z 10,27 MiB před měřením na 10,71 MiB. Po žádném z režimů nezůstalo aktivní čekání ani držená výstupní textura HDR. Nebyla zaznamenána ztráta zařízení. Při 60 měřeních běžícího procesu se počet otevřených systémových prostředků pohyboval od 258 do 262.

Při prvním průchodu SDR současně běžela část sestavování a jednotkových testů. Rozdíly mezi průchody nelze připsat pouze změnám v kódu. Intervaly nad 25 ms popisují nerovnoměrné rozložení výstupu, nikoliv nutně ztrátu snímku. Krátké zpoždění může posunout dokončení do sousední sekundy. VRAM je vzorkovaný údaj DXGI. Sloupce v souborech CSV sledují zvlášť paměť procesu a počet otevřených systémových prostředků.

## Další kontroly

Dvanáct krátkých testů AV1 prošlo včetně syntetického tlaku na VRAM, změn kvality za běhu a zpracování po vynechaném snímku. Při třicetisekundovém místním sdílení skutečného testovacího okna naměřila opravená DLL 60,00 FPS v SDR a 59,80 FPS v HDR. V HDR mělo šest mezer přes 25 ms už zachytávání. Kodek zpracoval všech 1 794 vstupních snímků. Čítač blokujícího čekání vlákna na GPU zůstal v obou režimech nulový. Prošlo také snímání 1080p se zvukem okna.

V prvním souběžném běhu běžné sady jednou selhalo připojení podle pozvánky. Samostatně prošel původní čtyřčlenný scénář pětkrát. Zvláštní lokální test prokázal, že 50 ms obsazený port při změně člena dříve vyčerpal všechny tři pokusy o nalezení místnosti. Při chybném otevření portu se nyní čeká nejprve 50 ms, interval postupně roste až na původních pět sekund. Tento opravený stav nebylo možné jednoznačně určit jako příčinu původního jednorázového výpadku.


V konečné sadě prošlo 390 běžných testů klienta a 15 testů aktualizačního enginu. Dále prošlo formátování, Clippy, nativní parser a čtyři kontroly vydání včetně přechodu z verze 0.71.0, opravy instalace, lokálního přenosu a obnovy. Protokoly s názvy `before-window-out.log`, `local-before-out.log` a `parallel-out.log` zachycují původní neúspěchy pro porovnání s opravenými běhy.

Balíčky zůstaly v místní výstupní složce. Aktualizaci chrání podpisy BUE2 Ed25519 a ML-DSA-65 stejným místním vydavatelským klíčem. Instalátor nemá podpis Windows Authenticode.
