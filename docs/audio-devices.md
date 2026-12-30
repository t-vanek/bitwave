# Zvuková zařízení ve Windows

> Návod popisuje [rozpracované funkce](../Project-state.md). Uvedené postupy a testy vyžadují odpovídající vývojovou verzi.

V **Nastavení → Zvuk → Hovor** rozbal Mikrofon nebo Výstupní zařízení. U každé položky s rozpoznaným připojením najdeš jeho typ. Po najetí na ovladač vybraného zařízení uvidíš dostupné podrobnosti. Po připojení nového zařízení můžeš použít **Znovu načíst zařízení**.

Pokud se u sluchátek zobrazuje reproduktor, rozbal **Výstupní zařízení** a v části **Ikona výstupu** vyber **Sluchátka**. Volba platí pro konkrétní výstup Windows i při používání výchozího zařízení. Volbou **Automaticky** zrušíš ruční nastavení. Změna ikony zachová hlasitost i ztlumení.

## Odpojení sluchátek

Ochrana při odpojení funguje i při vypnutém automatickém přepínání. Když během hovoru nebo poslechu sdíleného obrazu zmizí aktivní výstup sluchátek nebo přijímač ohlásí jejich vypnutí, BitWave pozastaví poslech a ztlumí mikrofon. U ikony poslechu se ukáže vykřičník. Hovor pokračuje.

Při vypnutém automatickém přepínání se poslech obnoví na stejných sluchátkách, i kdyby Windows mezitím zvolily reproduktory. Sluchátka použije i zvuk sdílení, který zapneš až po jejich návratu. Původní hlasitost a ruční ztlumení zůstanou zachované. Pokud chceš znovu používat aktuální výchozí výstup Windows, vyber ho v **Nastavení → Zvuk → Hovor**. Mikrofon i Push to Talk po návratu zapneš ručně.

U aktivních sluchátek se stav kontroluje přibližně po dvou sekundách i na pozadí. Při chybě výstupního proudu BitWave pozastaví poslech hned po zpracování chyby. U konektorů, které nehlásí vytažení kabelu, nebo přijímačů bez informace o vypnutí nelze takovou ochranu zaručit.

## Automatické přepínání

V **Nastavení → Zvuk → Hovor** zapni **Automaticky přepínat na sluchátka**. Přepínač je ve výchozím stavu vypnutý a jeho volba zůstane uložená. Automatika mění jen zvuk BitWave. Výchozí zařízení systému Windows zůstává stejné.

1. Po zapnutí funkce nebo připojení sluchátek se na ně přesměruje hovor, zvuk přijímaného sdílení a zvukové pozadí. Při výběru se zohledňuje i ručně opravená ikona výstupu.
2. BitWave ztlumí mikrofon a zablokuje Push to Talk. U USB a Bluetooth vybere mikrofon ze stejného fyzického zařízení. Při více odpovídajících mikrofonech má přednost výchozí vstup Windows, pokud k nim patří. Když přiřazení není jasné, můžeš vstup vybrat ručně.
3. Když se sluchátka během hovoru odpojí, poslech se pozastaví. BitWave čeká na návrat sluchátek, připojení nových sluchátek nebo ruční výběr jiného výstupu. Zvuk nepřesměruje na reproduktory jen proto, že je Windows zvolí jako výchozí.
4. Po opětovném připojení zůstane zachovaná hlasitost i ruční vypnutí poslechu. Mikrofon nebo Push to Talk znovu zapneš ručně. Pokud chceš, aby poslech po návratu zůstal vypnutý, vypni během čekání **Poslech po návratu zařízení** ve směšovači.

Ruční volba má přednost do dalšího připojení sluchátek. Automatické volby nepřepisují uložené ruční nastavení. Během testu mikrofonu je přepínání pozastavené.

Při zapnuté automatice se změny kontrolují přibližně po dvou sekundách. Ovladač musí ohlásit změnu zvukového zařízení nebo ji musí umět předat podporovaný přijímač. Pokud 3,5mm konektor používá stále stejný výstup či přijímač nehlásí vypnutí sluchátek, nelze odpojení spolehlivě zjistit. Samotný výpadek údaje o baterii přepnutí nevyvolá.

## Co indikátory znamenají

- **Mikrofon a poslech** mají oddělený stav v BitWave a ve Windows. Fyzické tlačítko se projeví, pokud jeho stav ovladač předá systému. Ticho v mikrofonu samo o sobě ztlumení nedokazuje.
- **Kabel / vestavěné** zahrnuje i interní zvukové adaptéry. U analogového konektoru nemusí být možné poznat, co je na druhém konci kabelu. Pouhé **USB** znamená, že typ připojení za adaptérem nelze spolehlivě určit. Virtuální směšovač může fyzické zařízení skrýt.
- U zvuku přes monitor, S/PDIF, jiného digitálního přenosu a síťového zařízení se použije [typ výstupu z Windows](https://learn.microsoft.com/en-us/windows/win32/api/mmdeviceapi/ne-mmdeviceapi-endpointformfactor), pokud ho ovladač rozlišuje.
- **Baterie** se zobrazí jen při platné hodnotě od 0 do 100 %. Znak **≈** označuje odhad z napětí nebo dílků. U páru špuntů se zobrazuje nižší z dostupných hodnot. **Nabíjení** a **Odpojeno** vyžadují odpovídající informaci od zařízení. Chybějící odpověď neznamená vybití.

## Rozšířené profily

Pro vstupy a výstupy dostupné ve Windows se používají údaje ovladače. BitWave hledá baterii také mezi službami téhož zařízení a ve standardním údaji HID Battery Strength. Vybrané modely mají navíc vlastní dotazy na stav přijímače.

| Výrobce | Příklady rodin s profilem |
| --- | --- |
| SteelSeries | Arctis Nova 5, Nova 7, Nova Pro Wireless, Elite, Arctis 7+, GameBuds |
| Logitech a ASTRO | G533, G535, G733, G933, G935, PRO X Wireless, A50 |
| HyperX | Cloud II Wireless, Cloud III Wireless, Cloud Alpha Wireless |
| Corsair | Void, HS70, HS80 RGB Wireless, Virtuoso |
| Sony | INZONE H5, H9 II, Buds |
| ASUS ROG | Pelta, Delta II, Cetra SpeedNova, Cetra Open |
| JBL | Quantum včetně vybraných kabelových režimů |
| Razer | BlackShark V2 HyperSpeed, Kraken V4, V4 Pro, Kitty V3 Pro |

Rozhoduje konkrétní identifikátor USB a rozhraní HID (`src/audio/receivers.h`). Jedna řada může mít několik revizí, přijímačů a kabelových režimů. U neznámých zařízení se neposílají příkazy výrobců. BitWave páruje rozhraní podle [kontejneru zařízení Windows](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/devpkey-device-containerid). Při změně výstupu zahodí staré výsledky.

Seznam zařízení používá metadata Windows. Mimo aktivní ochranu a automatické přepínání běží dotazy na baterii vybraného vstupu a výstupu na pozadí přibližně po 30 sekundách, při hlášeném odpojení po 5 sekundách. Zapnutá automatika kontroluje také podporované přijímače dalších sluchátek. Samotná detekce nespouští nahrávání ani přehrávání.

## Ověření

Na Arctis Nova 5 s přijímačem USB 1038:2232 se ověřilo čtení baterie pro oba směry. Při testu fyzického tlačítka se změnila kontrolka mikrofonu, ale nebyla zjištěna spolehlivá změna hlášeného stavu. Ostatní rodiny mají testy se simulovanými daty. Funkčnost s každou verzí firmwaru vyžaduje ověření na příslušném zařízení.

V prostředí Developer PowerShell pro Visual Studio spusť z kořene projektu následující příkazy.

```powershell
cargo test --locked --bin bitwave -- headphone_disconnect automatic_audio audio_link output_kind listening_icon restart_restores_media_without_opening_streams
cl.exe /nologo /std:c++20 /EHsc /utf-8 tools/AudioReceiverTests.cpp /Fotarget/AudioReceiverTests.obj /Fetarget/AudioReceiverTests.exe
.\target\AudioReceiverTests.exe
```

Lokální kontrola zařízení se spouští zvlášť. Vypíše také názvy zařízení.

```powershell
cargo test --locked --bin bitwave -- --ignored --nocapture windows_automatic_audio windows_audio_link windows_endpoint_mute_read_only windows_default_output_kind
```

Pokud jsou připojená sluchátka, následující test otevře tichý výstup, simuluje ztrátu zařízení a ověří obnovení zvukového proudu v obou režimech. Nezapíná mikrofon.

```powershell
cargo test --locked --bin bitwave -- --ignored --nocapture windows_headphone_disconnect_manual windows_silent_output_recovery --test-threads=1
```

Zdrojem údajů o USB rozhraních a formátech zpráv je [BatteryTray](https://github.com/qu1ncky/BatteryTray/blob/main/docs/en/devices.md). Licenční údaje jsou v [NOTICE.md](../media/NOTICE.md).
