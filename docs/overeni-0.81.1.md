# Ověření BitWave 0.81.1 pro Windows x64

Všech **34 zbylých testů** z [ověření verze 0.81.0](overeni-0.81.0.md) má úspěšný výsledek. Původní běh odhalil jednu chybu při ukládání na dlouhé cestě. Po opravě prošel původní scénář i tři nové regresní testy. Opakování téhož testu ani různé režimy 4K se do počtu nezapočítávají dvakrát.

| Oblast | Počet | Co testy ověřily |
| --- | ---: | --- |
| Windows, zvuk, TPM a NTFS | 5 | Detekce zařízení a místní přehrávání, dostupnost TPM, práce s klíčem, Windows Hello a odmítnutí pevného odkazu |
| Síť | 5 | Vyhledávání na LAN, dělení místního katalogu DHT, veřejné STUN, Mainline DHT a spojení přes relay iroh |
| Historie | 4 | Oprava od člena, doplnění 17 000 událostí, kompakce a historie se 100 000 událostmi |
| Soubory | 2 | Zastavení poskytování bloků a přenos 20 GiB od více účastníků |
| AV1 a DirectX 12 | 15 | Pět měření včetně půlhodinového, šest testů kodeku, správa HDR textur, obnova obrazu v síti a dva testy obnovy zařízení |
| Sdílení okna | 3 | Ztráta zařízení při sdílení, náhled a zvuk aplikace, zachycení ve 4K SDR i HDR |
| **Celkem** | **34** | |

## Oprava ukládání

Test vypnutí sdílení selhal dvakrát před vlastní kontrolou poskytování bloků. Při ukládání šifrovaného záznamu o souboru hlásil Windows chybu 3. Zkrácení cesty ke složce profilu umožnilo stejnému testu projít i bez opravy.

Funkce `MoveFileExW` dostávala cestu bez rozšířeného zápisu Windows. Pokud cesta včetně koncové nuly přesáhne limit `MAX_PATH`, BitWave nyní převede existující nadřazený adresář na úplnou cestu v rozšířeném zápisu a připojí konečný název. Cílový soubor ještě nemusí existovat. Přesun zůstává na stejném svazku a dosavadní pravidlo pro povolení přepsání zůstává v platnosti.

Dva testy před opravou selhaly a po ní prošly. Pokrývají šifrované záznamy a přesun s povoleným i zakázaným nahrazením souboru. Třetí test přidává přesun adresáře při obnově do hluboko zanořeného profilu a zpět.

## Soubory, historie a identita

- Tři místní účastníci pracovali se souborem o velikosti 21 474 836 619 bajtů. První příjemce pozastavil stahování po prvním GiB. Druhý získal soubor ze dvou zdrojů za 103,53 s. Po odpojení autora a odstranění testovacího zdroje první příjemce dokončil přenos za dalších 101,73 s. Test kontroloval velikost, dva přispěvatele a údaje na pěti pozicích včetně konce souboru. Obě relace běžely na jednom počítači.
- U 4 097 událostí klesl objem dat z 15 697 552 na 2 738 752 bajtů, tedy o 82,6 %. Na sestavení 0.81.1 trvala kompakce do 128 skupin 8,22 s a opětovné otevření 0,88 s. Test se 100 000 událostmi ověřil 3 124 skupin.
- Windows Hello a TPM potvrdily spárování a obnovu dočasných údajů. Test zaznamenal odstranění obou dočasných klíčů. Veřejné síťové testy používaly testovací údaje. STUN a Mainline DHT neoznámily místnost.

## Výkon 4K AV1

Půlhodinové měření syntetického obrazu na jednom počítači zahrnovalo kódování i dekódování, s cílem 60 FPS a 45 Mb/s. Každý režim měl po zahřátí vlastní měřené okno 900 sekund.

| Režim | Dekódováno | Průměr FPS | Snímků za sekundu | Latence P95 | Nejdelší interval | VRAM před / maximum / po |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| SDR 8 bitů | 53 994 | 59,99 | 54–61 | 11,55 ms | 110,68 ms | 10 / 420 / 11 MiB |
| HDR 10 bitů | 54 000 | 60,00 | 60–60 | 9,89 ms | 27,50 ms | 10 / 878 / 11 MiB |

V SDR bylo v sekundě s indexem 434 předáno i dekódováno 54 snímků. Vzorek v tu chvíli nehlásil tlak na VRAM. Příčinu zpoždění z tohoto měření nelze určit. V HDR se uvolnily všechny čtyři vytvořené HDR textury. V obou režimech bylo na konci nula aktivních čekání. Souběžně probíhaly další testy a sestavování. Tento test vyžaduje průměr přes 30 FPS, žádnou prázdnou sekundu a uvolnění prostředků. Úspěch sám o sobě nezaručuje stabilních 60 FPS v hovoru přes internet.

Na sestavení 0.81.1 dosáhl desetisekundový test při stálé kvalitě, při souběžném převodu druhého obrazu i při simulovaném tlaku na VRAM 60 FPS v obou režimech. Při čtyřech změnách parametrů včetně přechodu na 1080p a zpět se dekódovalo 600 z 600 snímků v SDR a 599 z 600 v HDR.

### Sdílení vyhrazeného okna

- Testoval se pouze zdroj vytvořený testovacím skriptem. V 1080p se dekódovalo 403 snímků a přijalo 1 986 stereofonních paketů. Test zaznamenal 53,25 FPS po zahřátí a 24,00 FPS po přepnutí na 24 FPS.
- V běžném režimu se po dobu 30 sekund ve 4K přeneslo 1 262 snímků SDR (42,07 FPS) a 1 603 HDR (53,43 FPS). Následný přechod na 1440p fungoval v obou případech. Zdroj testu v tomto režimu používá běžný časovač a test hodnotí funkčnost včetně barev, náhledu a návaznosti obrazu.
- Na AMD Radeon RX 7900 XTX test vyvolal ztrátu zařízení DirectX 12 pouze v testovacím procesu. Po obnově ověřil 12 nových 4K HDR snímků, stejného sdílejícího účastníka, rozepsanou zprávu a spojení. Celá zkouška včetně ukončení okna trvala 1,60 s. Systémový ovladač se nerestartoval.

### Dodatečná kontrola 4K60 a ovladače

**Přísná časová kontrola neprošla v SDR ani HDR.** Jde o další varianty testu `capture_uhd_window` se zapnutou volbou `-Strict60`. Jejich výsledky jsou v souboru `strict60.csv` a ve výpisu všech běhů. V tabulce funkčních zkoušek výše se počítá standardní varianta. Přísná zkouška požaduje alespoň 1 799 nových snímků za 30 s, v každé sekundě alespoň 59 a maximální rozestup 25 ms. Omezuje také 99. percentil na 20 ms a zakazuje opakování obrazu.

| 4K, 30 s | Snímky z Windows | Předáno rozhraní příjemce | FPS po dekódování | Mezery nad 25 ms v časech Windows |
| --- | ---: | ---: | ---: | ---: |
| SDR s přesným časovačem | 1 755 | 1 755 | 58,50 | 45 |
| HDR s přesným časovačem | 1 797 | 1 797 | 59,90 | 3 |
| SDR po samostatném měření vstupu | 1 544 | 1 544 | 51,47 | 256 |
| SDR se šesti výpočetními vlákny | 1 530 | 1 530 | 51,00 | 270 |
| SDR se šesti vlákny, opakování | 1 414 | 1 414 | 47,13 | 386 |

Systém u Radeon RX 7900 XTX zaznamenal 27. prosince 2026 přechod z 32.0.32031.5009 ([Adrenalin 26.12.1](https://www.amd.com/en/resources/support-articles/release-notes/RN-RAD-WIN-26-12-1.html)) na 32.0.32029.2010 ([26.11.2](https://www.amd.com/en/resources/support-articles/release-notes/RN-RAD-WIN-26-11-2.html)). Poslední start systému vychází podle doby běhu přibližně na 23:10, instalace aktuální verze proběhla kolem 23:15. Windows potvrdil restart grafického zařízení v 23:15:12. Další restart systému před zkouškami neproběhl. V době zkoušek měl monitor režim 3 440 × 1 440 při 60 Hz. Zdrojové okno mělo 3 840 × 2 160. Kontrola událostí systému a aplikací od začátku měření neukázala pád grafického ovladače nebo kompozitoru. Záměrné odebrání zařízení uvnitř procesu patří do samostatného testu.

Při samotném snímání bez převodu, kodeku, náhledu, místnosti a sítě bylo zjištěno 1 795 snímků a pět mezer nad 25 ms. Při šesti výpočetních vláknech vstoupilo v prvním samostatném měření 1 577 snímků s 223 delšími mezerami, ve druhém 1 423 snímků s 377 delšími mezerami. [Dřívější měření](mereni-4k-zatez.md) z 26. prosince na stejném počítači se šesti vlákny zachytilo za 30 s 1 793 snímků a sedm mezer přes 25 ms. Samostatné snímání a celý přenos jsou po sobě jdoucí úseky, takže jejich rozdíl nevyjadřuje ztrátu způsobenou kodekem.

Výpadky na vstupu se objevovaly už před přeinstalací. Verze aplikace, zatížení i čas měření se liší. Podíl ovladače, zdrojového okna a kompozitoru nelze spolehlivě oddělit bez opakovaného porovnání obou ovladačů za stejných podmínek. Při ověřování se neměnil ovladač ani nastavení Windows.

## Rozsah a sestavení

Z posledních úspěšných běhů připadá 22 na sestavení 0.81.1. Na původní 0.81.0 proběhlo 11 testů včetně Windows Hello, veřejné sítě a půlhodinového testu. Přenos 20 GiB proběhl na sestavení s opravou před zvýšením čísla verze. V přehledu má označení `0.81.0+fix`. Použitá knihovna `BitWave.Media.dll` má v obou verzích shodný SHA-256 `5aabd7381a55f6b4cbaaabe42db576e6e2cc90d50fd5907ad2d72b60f2ff09b6`.

V 0.81.1 navíc prošlo 508 běžných testů klienta včetně tří nových, 15 testů aktualizačního enginu, pět dalších testů Windows, čtyři testy vydání a deset testů webu. Výpis 42 vynechaných testů klienta a jednoho testu enginu odpovídá přesně součtu 34 specializovaných, pěti systémových a čtyř testů vydání. Prošlo také formátování, Clippy se zákazem varování a sestavení v režimu release.

V odděleném profilu prošla kontrola podpisu BitWave Update Engine, aktualizace z 0.81.0 na 0.81.1, oprava instalace, předání aktualizace a obnova historie po restartu. Kontrolní součty SHA-256 odpovídají ověřeným balíčkům. Instalátor nemá podpis Windows Authenticode. Balíčky jsou místní, bez zveřejnění a instalace do běžného profilu.
