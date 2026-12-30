# Dva počítače a přenos AV1 přes internet

Cílem je odlišit výkon enkodéru, přenos přes skutečnou síť a výkon dekodéru. Test vyžaduje dva souhlasící účastníky, každý na jiném internetovém připojení. Pozvánku předávejte soukromě. Použijte běžné zabezpečení aplikace. Účastníci a případná přenosová infrastruktura vidí síťové údaje stejně jako při běžném hovoru. Žádné porty ani firewall se tímto postupem nemění.

1. Na každém stroji použijte stejnou verzi BitWave a odpovídající BitWave.Media.dll. Zapište si označení GPU, verzi ovladače, stav HDR, obnovovací frekvenci a typ připojení. Model zařízení do CSV nevstupuje. Ověřte podporu požadovaného režimu v **Nastavení → Výkon videa**. Testujte samostatně SDR a HDR.
2. V soukromé místnosti ponechte pouze testovací dvojici. Vypněte zvuk aplikace ve sdílení a nezapínejte mikrofon. Na straně zdroje spusťte z kořenové složky projektu v PowerShellu 7.2 nebo novějším příkaz níže. Přepínač Window spustí pouze okno s animovaným nápisem bez zachytávání obrazovky. Při zadané délce se nepouští ani zvuk. Udržujte okno viditelné.
3. Sdílejte pouze **BitWave controlled media fixture**. Ověřte v náhledu výhradně zkušební obraz a skutečnou velikost 3840 × 2160. Pokud zdroj nedosahuje 4K, zapište skutečnou velikost. Nastavte 60 FPS, limit 25 Mb/s, automatický režim Kvalita a stejný profil na všech opakováních. Zapište vyjednaný formát a cestu P2P nebo relay. Zkušební okno je jednoduchá pohyblivá plocha, kterou lze snáze komprimovat než hru. Zapnuté HDR ověřuje přenosový režim, nikoli věrnost referenčních HDR barev.
4. Po minutě zahřátí oba účastníci spustí **Nastavení → Výkon videa → Měření plynulosti**. Potom zavřete nastavení a ponechte přenos viditelný. Při skrývání obrazu může klient záměrně zastavit dekódování. Měření nespouštějte při práci s jinými soukromými okny.
5. Prvních deset minut měřte běžné připojení. V minutách 10–15 použijte omezení uploadu na 2 Mb/s jen na vlastní testovací lince, pokud ho umožňuje připravený síťový simulátor. Pak omezení uvolněte. V minutách 20–25 přepněte z 4K na 1080p a v minutě 25 zpět. Zapište skutečné časy změn a případná odpojení. Bez simulátoru tuto část označte jako neomezenou. Nezapočítávejte ji jako řízené zahlcení.
6. Ve 30. minutě oba před ukončením sdílení stisknou **Kopírovat CSV** a uloží prostý text do samostatných souborů UTF-8. Záznam obsahuje jen číselné údaje po sekundách. Při změně streamu se může měření ukončit dříve. CSV se automaticky nikam neodesílá. Před případným předáním výsledků druhému účastníkovi ověřte jeho obsah.
7. Prohoďte vysílač a přijímač. Pro srovnání ovladačů zopakujte stejný scénář alespoň třikrát v každém směru. Počítejte s přenosem až několika GB na běh.

## Spuštění zdroje

```powershell
pwsh -NoProfile -STA -File ./tools/Video-Fixture.ps1 -Window -Uhd -Strict60 -RunSeconds 2100
```

## Porovnání dvou lokálních souborů

```powershell
./tools/Compare-VideoTrial.ps1 -Sender ./zdroj.csv -Viewer ./divak.csv
```

Skript měří každou stranu samostatně. Časy nejsou synchronizované. FPS počítá z dokončených snímků za celou dobu včetně prázdných sekund. PeakGapMs označuje nejdelší interval mezi dokončenými snímky. Hranice pro GapsAtLeast250ms je 250 ms včetně. Ověřte i koncové ticho TerminalSilenceMs, dobu bez dokončeného snímku po posledním snímku. Complete30min pouze potvrzuje délku měření. SecondsEndingInUHD počítá intervaly podle rozměrů posledního snímku v každém z nich. Maxima latence kodeku a RTT nelze sčítat do odhadu zpoždění obrazu na displeji. Mbps vychází z hlavního kódovaného obrazu na straně odesílatele a z dekódovaných dat na straně příjemce. PeakVideoUploadMbps je nejvyšší zaznamenaný součet dokončených zápisů videa včetně dalších kopií a úsporné varianty, bez režie transportu. CSV neobsahuje obraz. Objektivní porovnání pixelů se provádí samostatně při místních testech hardware_av1_strict_mesh_recovery a hardware_av1_full_mesh_recovery.
