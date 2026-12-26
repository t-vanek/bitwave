# BitWave 0.64.0 – ochrana zařízení

## Jak zámek zapnout

V **Nastavení → Zabezpečení** zapni **Vyžadovat odemčení BitWave**. Předvolený **Zvýšený** profil vyžaduje Windows Hello a po pěti minutách nečinnosti odpojí místnosti. **Maximální** zkracuje výchozí interval na minutu a zamyká i při zavření do oznamovací oblasti. **Standardní** nabízí místní heslo nebo Windows Hello, po patnácti minutách skryje obsah a ponechá chaty připojené. Interval si můžeš změnit na 1 až 60 minut. Po potvrzení nastavení můžeš zámek vyzkoušet tlačítkem **Zamknout nyní**.

Při prvním nastavení se vyžaduje místní heslo, s Hello slouží pro obnovu. Přístup do aplikace si nastavuje každý uživatel na tomto zařízení sám. Aktualizace nemění přístupová hesla k místnostem ani klíče identity.

## Co se ověřilo

- Sestavení pro Windows x64 prošlo kontrolou formátu, Clippy se zákazem varování i sestavením v režimu release s uzamčenými verzemi balíčků. V běžné sadě prošlo 260 testů z 260. Dalších 25 scénářů se spouští samostatně.
- Testy pokryly výběr profilů, časové hranice, kolizi zkratky, potvrzení změn dosavadní metodou, chybné místní heslo, zpoždění dalšího pokusu, správné heslo a jednorázovost souhlasu. Po zámku se neprovedla dříve vyžádaná operace ani při pozdním kladném výsledku. Test uzamčeného okna kontroloval, že vykreslený text neobsahuje předchozí chat.
- Ověření profilu v dočasné složce zahrnulo uložení přes DPAPI, nové načtení, odmítnutí poškozených dat a chybějícího souboru při existujícím záznamu o konfiguraci. Ochrana se při chybě automaticky nevypíná.
- Ověření médií zahrnulo více místností, plnou frontu příkazů, opožděné přidělení sdílení a zamčení během výpadku. Běžné přerušení sítě zachovalo nastavení ztlumení a ruční zastavení. Po zamčení se média sama neobnovila. Kontroly pokryly i přiřazení rozepsaného textu ke správné uložené místnosti, skrytí obsahu oznámení, upozornění na nového příjemce a časovač nepřítomnosti ostatních členů.
- Na skrytém okně se podařilo zaregistrovat události relace a ověřit, že Windows na tomto zařízení hlásí dostupné Hello. Simulované zprávy o uspání a uzamčení nastavily příznak blokující média. Další tři testy s tichými vzorky ověřily přehrávání na výstupním zařízení, zvuky oznámení a ovládání hovoru z jiné karty.
- Sedm hardwarových testů DirectX 12 a AV1 prošlo včetně přepnutí barevného režimu, změn rozlišení, práce s frontami, obnovy obrazu po chybě a přenosu požadavku na opravu mezi místními klienty.

## Přenos obrazu a zvuku

Testy používaly jen vlastní animované okno s kontrolou PID. Každý přísný test měřil 30 sekund 4K HDR při 60 FPS. Limity zůstaly stejné jako v 0.63.0. Nejdelší přípustná mezera byla 25 ms, 99. percentil nejvýše 20 ms. Výsledek se týká předání dekódovaného obrazu aplikaci.

| Měření | Vstupy z Windows | Nové vstupy enkodéru | Předáno příjemci | Výsledek |
| --- | ---: | ---: | ---: | --- |
| 4K HDR, první běh | 1 799 | 1 799 | Test skončil před vyhodnocením | Neprošel. Nejdelší mezera byla 32,366 ms už na vstupu z Windows a 32,399 ms u enkodéru. |
| 4K HDR, druhý běh | 1 800 | 1 800 | 1 800 | Prošel. Každou sekundu 60 snímků, bez opakování. U příjemce P99 17,608 ms, maximum 18,154 ms. |
| Přepnutí na 1440p, 3 s | 180 | 180 | 180 | Prošlo. U příjemce maximum 18,111 ms. |

U samostatného testu 1080p se dekódovalo 426 ze 426 snímků, prošlo 1 984 stereofonních paketů tichého zvuku. Po zahřátí se naměřilo 60 FPS a po změně nastavení 24 FPS. Proběhlo také předání AV1 přes dalšího účastníka.

## Kontrola vydání

Ve třech samostatných testech prošlo ověření podpisu aktualizace, její přenos mezi místními klienty a obnova zálohy historie v odděleném procesu s dočasným profilem. Velopack připravil verzi 0.64.0 nad izolovanou kopií 0.63.0. Kontrola porovnala obsah přenosného ZIPu s balíčkem a sestavenými soubory. Skutečná instalace uživatele zůstala beze změny.

Soubor `BitWave.bwupdate` má podpis vydavatele ověřovaný aplikací. Kopie `BitWave.ozupdate` má shodný obsah pro starší klienty. Instalátor a hlavní spustitelný soubor nemají podpis Authenticode. Balíčky vznikly místně.

Celkem prošlo 260 běžných a 16 samostatně spuštěných testů včetně opakování přísného měření 4K. Devět dalších specializovaných testů se pro tuto verzi nespouštělo. Jde o dva dlouhé testy archivu, dva velké přenosy historie, test katalogu DHT, multicast a tři scénáře využívající veřejnou síť.

## Hranice ověření a ochrany

- Ověření přes Windows Hello vyžaduje viditelné okno a výslovný úspěch systémové výzvy. Během automatických testů se počítač nezamykal ani neuspával. Výsledky potvrzení, odmítnutí a pozdního dokončení jsou v testech simulované. Skutečné přihlášení PINem, otiskem nebo obličejem a přepnutí účtu ve Windows zbývá vyzkoušet s uživatelem.
- Test pozvánky v egui pracoval s vlastní schránkou v paměti. Testy nečetly ani neměnily systémovou schránku. Při běžném použití nativní kód kontroluje vlastníka a pořadové číslo při otevřené schránce. Pokud je schránka obsazená, zkouší to za běhu později. Při pádu procesu nebo pokud správce schránky už vytvořil kopii, vymazání nelze zaručit.
- Reálný mikrofon ani běžná plocha uživatele se nesnímaly. Testy na jednom počítači nezaručují shodné časování na jiné grafické kartě nebo přes internet. Zamčení nezruší data již odeslaná příjemci.
- Heslo se ověřuje přes PBKDF2-HMAC-SHA256 s náhodnou 16bajtovou solí a 600 000 iteracemi. Nastavení a ověřovací údaj chrání DPAPI účtu Windows v souboru `%LOCALAPPDATA%\OzvenaP2P\endpoint.dpapi`. Samostatný záznam `endpoint.configured` pomáhá rozlišit ztrátu souboru od nové instalace. Nastavení zámku se nepřenáší v záloze místnosti nebo identity.
- Jde o omezení přístupu přes aplikaci na tomto zařízení. Historie a klíče zůstávají pod dosavadní ochranou Windows. Zámek nezajišťuje ochranu před škodlivým kódem pod stejným účtem, správcem počítače ani záměnou celého místního profilu. Nepřidává další vrstvu šifrování vázanou na TPM. Testy představují funkční ověření.

## Podklady k rozhraním Windows

- [Ověření přes systémové okno Windows Hello](https://learn.microsoft.com/en-us/windows/win32/api/userconsentverifierinterop/nf-userconsentverifierinterop-iuserconsentverifierinterop-requestverificationforwindowasync)
- [Ochrana dat pomocí DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata)
- [Formáty schránky a pravidla pro historii](https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-formats)
