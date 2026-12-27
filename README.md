# BitWave 0.66.0

Aplikace pro Windows 11 24H2 (sestavení 26100) nebo novější, x64, v Rustu a egui. V každé místnosti může až 10 účastníků psát do společného chatu, mluvit a sledovat jeden sdílený zdroj obrazu. Novou instalaci spustíš souborem BitWave-win-Setup.exe.

## Rozložení místnosti

- **Vpravo** najdeš členy otevřené místnosti, jejich avatary a stav hovoru. Zelený rámeček ukazuje, kdo mluví. Najeď na člena myší a uvidíš stav mikrofonu i způsob připojení. Křížkem seznam skryješ. Tlačítko s postavami a počtem členů v záhlaví ho znovu otevře.
- **Vlevo** přepínáš mezi připojenými a uloženými místnostmi. Každá se zobrazí jen jednou. Číslo v zeleném odznaku ukazuje nepřečtené zprávy. Najeď na řádek a hvězdičkou změň oblíbené. Pravým tlačítkem otevřeš nastavení a přiřazení do složky.
- **Hledat místnost** funguje i bez české diakritiky. Když zrovna nepíšeš, stiskni **/** a zadej název. Enter otevře první výsledek. Když nic nenajdeš, můžeš překlep rovnou opravit. Esc zruší hledání. Pokud byl seznam před stisknutím **/** sbalený, po zrušení hledání nebo výběru místnosti se znovu sbalí. Filtry **Oblíbené** a **Složky** zúží výběr.
- Tlačítkem vedle loga seznam sbalíš na ikony připojených a oblíbených místností. V úzkém okně se seznam vysune přes chat. Zavřeš ho výběrem místnosti, kliknutím mimo seznam nebo klávesou Esc. Dokud je seznam vysunutý nebo spravuješ složky, zprávy v zakrytém chatu zůstávají nepřečtené. Ovládání hovoru dole je dál dostupné.
- BitWave si po restartu pamatuje ruční sbalení seznamu místností a skrytí členů. Automatické zúžení panelu podle šířky okna tuto volbu nemění.
- **Dole** najdeš profil, nastavení zvuku, poslech, mikrofon, sdílení obrazovky a Přátele. Zeleným sluchátkem se připojíš k hovoru s vypnutým mikrofonem. Červeným zavěsíš. Pokud voláš nebo sdílíš v jiné místnosti, kliknutím na její název se vrátíš. Vedle nastavení zvuku dál vidíš typ otevřené místnosti a počet lidí v jejím hovoru. Oranžová ikona monitoru v seznamu místností označuje tvoje vlastní sdílení. Tlačítko úplně vpravo opustí otevřenou místnost.
- **V záhlaví** najdeš hledání, připnuté zprávy, nastavení a kopírování pozvánky. Posuvníky vedle názvu otevřou nastavení místnosti, ozubené kolo otevře nastavení aplikace. Najeď na odznak **999+** pro přesný počet nepřečtených zpráv. Kliknutím přejdeš k první nepřečtené zprávě.

## Osobní nastavení místností v 0.66.0

Klikni na ikonu posuvníků vedle názvu chatu, na řádku v levém panelu nebo v seznamu **Moje místnosti**. Uložené místnosti můžeš nastavit i bez připojení. U již připojené místnosti se otevře její chat. Probíhající hovor a sdílení zůstanou v původní místnosti.

- **Výchozí** přebírá aktuální nastavení aplikace. Kliknutím přepneš volbu na **Vlastní**. Dalším kliknutím vrátíš dědění. **Obnovit výchozí na této kartě** zruší jen přepisy zvolené kategorie. Změny potvrď přes **Uložit**. Křížek nebo Esc neuložené osobní volby zahodí.
- **Vzhled** nabízí náhled barev, vzor a krytí pozadí, jas, kompaktní zprávy a omezení pohybu. Výchozí motiv nastavíš v aplikaci pod **Vzhled chatu**.
- **Oznámení** umožní ztišit místnost na hodinu, osm hodin, den nebo trvale. Lze ponechat jen zmínky a odpovědi na vlastní zprávy dostupné v načtené části chatu. Ztišení zachová počítadlo nepřečtených zpráv. Soukromé zprávy přátel mají samostatná upozornění.
- **Hovor** upraví poslech, citlivost, potlačení šumu, ozvěny a špiček, prostorový zvuk, vyrovnání hlasitosti a Push to Talk. Volitelné automatické připojení při zahájení hovoru funguje jen v aktivním chatu s volným zvukem. Mikrofon zůstane vypnutý. Při změně režimu Push to Talk během hovoru mikrofon znovu ručně povol.
- **Pozadí** přebírá zvukové pozadí aplikace nebo nabízí vlastní stopu s hlasitostí či ticho.
- **Video** nastaví rozlišení, FPS, datový tok, režim barev, adaptivní přenos a volitelné otevření obrazu v obraze při minimalizaci. Zdroj a zvuk sdílení vybíráš znovu při každém spuštění. Automatický poslech a automatický obraz v obraze jsou ve výchozím stavu vypnuté.
- **Obecné** je dostupné po vstupu. Správa pozvánek, hesla, profilu a připojení používá dosavadní pravidla.

Osobní volby se ukládají do chráněného místního souboru `rooms.ambience` podle identity místnosti. Stejné názvy se nesmíchají. Při zapomenutí místnosti se její volby odstraní. U dočasné návštěvy zůstanou pouze v paměti. Starší volby zvukového pozadí se načtou i po aktualizaci. Po zápisu nového formátu je starší verze aplikace nepřečte. Osobní volby se neposílají ostatním a nejsou součástí přenosné zálohy místnosti.

## Přátelé a soukromé hovory

Na úvodní obrazovce je tlačítko **Přátelé** vedle loga. V místnosti ho najdeš ve spodní liště.

1. Oba otevřete stejnou místnost v této verzi BitWave. V části **Přátelé → V této místnosti** vyber člověka a klikni na **Poslat žádost**. Kliknutím na ID zkopíruješ celý veřejný klíč. Přezdívka se může měnit nebo být v každé místnosti jiná.
2. Druhá strana vybere žádost a klikne na **Přijmout**. Pokud jste se mezitím odpojili, znovu se potkejte ve společné místnosti, aby se potvrzení doručilo. U staršího klienta bez podpory přátel žádost zůstane čekat.
3. Po potvrzení si můžete psát i po odchodu ze společné místnosti. **Volat** je dostupné u stavů Online a Pryč. Příchozí hovor vyžaduje přijetí. Mikrofon zapneš zvlášť, případně povolíš Push to Talk. Mezi místnostmi můžeš přepínat. Přímé volání, hovor v místnosti a vlastní sdílení obrazovky nelze provozovat souběžně. Uzamčení aplikace přímý hovor ukončí.

**Stav** si vybíráš ručně. Změna se uloží na tomto zařízení. Vlastní zprávu o délce do 100 znaků potvrdíš klávesou Enter nebo tlačítkem Uložit. **Nerušit** potlačí příchozí upozornění a odmítne přímé hovory. Zprávy dál přicházejí. **Neviditelný** zobrazí přátelům Offline, skryje stavovou zprávu a potlačí indikátor psaní i příchozí přímé hovory. Spojení zůstává aktivní kvůli doručování. Ostatní ve společné místnosti tě nadále vidí, stejně jako při běžném P2P spojení mohou zjistit tvou síťovou adresu.

**Soukromí a historie.** Každé potvrzené přátelství má vlastní spojení pro dvě ověřené identity, samostatnou podepsanou historii a vlastní vyhledávání protistrany. Pro jedno přátelství se připojí nanejvýš jedno zařízení na každé straně. Kontakty se ukládají lokálně s ochranou profilu Windows a případně zapnutou ochranou TPM. Záloha identity a export místnosti nezahrnují seznam přátel. Soukromý chat podporuje text. Při psaní offline se zprávy uloží lokálně. Pro výměnu zpráv musí být oba klienti současně dostupní. Přátelé se připojují automaticky, i když nemáš otevřenou místnost. Každý kontakt proto využívá další síťové a paměťové prostředky.

**Zmínky a psaní.** V chatu místnosti napiš `@`, šipkami vyber aktuální přezdívku a potvrď Enterem. Kliknutím můžeš vybrat i jméno s mezerami. `@everyone` osloví všechny v místnosti. Zmínky jsou součástí textu a starší text se při přejmenování nepřepisuje. Indikátor psaní se přenáší bez rozepsaného textu a po několika sekundách nečinnosti zmizí.

**Oblíbené a složky.** Na úvodní obrazovce nebo v levém panelu označ místnost hvězdičkou. Přes **Složky** vytvoříš nebo přejmenuješ složku. Pravým tlačítkem na místnost ji zařadíš do jedné složky. Současně může zůstat mezi oblíbenými. Zrušení složky zachová místnosti i zprávy. Toto uspořádání je soukromé pro dané zařízení.

## Šifrování identity a historie v 0.65.0

**Aktivace je dobrovolná a převod trvalý.** Po aktualizaci se místní data nezmění, dokud aktivaci nedokončíš. Předem ulož šifrovanou zálohu identity a každé důležité místnosti mimo počítač. Starší verze BitWave nově chráněná data nepřečtou. Nepouštěj je nad stejným profilem.

1. V **Nastavení → Zabezpečení** zapni a ulož **Zvýšený** nebo **Maximální** profil s Windows Hello. V části **Šifrování identity a historie** zkontroluj dostupnost TPM 2.0.
2. Vyber **Připravit šifrování při dalším spuštění…** a potvrď Windows Hello. Ukonči BitWave přes nabídku u hodin a znovu ho otevři. Tím zabráníš zápisu chatu během převodu.
3. Po odemčení si opiš obě řádky obnovovacího kódu na bezpečné místo mimo počítač. Po aktivaci ho aplikace znovu nezobrazí. Na další obrazovce zadej všech 64 znaků ze své kopie. Mezery a pomlčky jsou volitelné.
4. Vyber **Ověřit a zašifrovat** a potvrď systémové výzvy. BitWave nejprve ověří původní soubory a použitelnost obou klíčů. Pokud převod přeruší výpadek napájení nebo chyba zápisu, odstraň příčinu a znovu odemkni aplikaci. Nemaž soubory profilu.
5. Dokončení poznáš podle stavu **Aktivní · TPM 2.0 a Windows Hello**. Při zamčení se uzavře také přístup k místním datům. Po odemčení se připojí místnosti s povolenou obnovou. Hovor a sdílení spustíš ručně.

**Při výměně TPM nebo změně Windows Hello** nejprve zprovozni TPM 2.0 a Windows Hello v původním profilu Windows. Na zamčené obrazovce zvol **Obnovit přístup po výměně TPM nebo změně Hello**, zadej obnovovací kód a potvrď nové spárování. Kód zůstane platný. Místní heslo z verze 0.64.0 samo šifrovaná data neotevře.

Kód potřebuje původní data, soubory ochrany a fungující DPAPI účtu Windows. Pro přenos na nový počítač nebo při ztrátě profilu použij samostatné zálohy identity a místností. Staré zálohy a zbytkové kopie mimo spravované úložiště se automaticky nepřevádějí. Šifrování chrání uložená data. Po odemčení aplikace s obsahem a podpisovými klíči pracuje v paměti. Podrobnosti jsou v souboru `docs/overeni-0.65.0.md` ve zdrojovém archivu.

## Ochrana zařízení v 0.64.0

Následující postup obnovy místním heslem platí jen bez aktivního šifrování TPM z verze 0.65.0.

V **Nastavení → Zabezpečení** zapni **Vyžadovat odemčení BitWave**, vyber profil a klikni na **Zapnout zámek…**. Při prvním nastavení potvrď Windows Hello, pokud ho profil používá, a vytvoř si místní heslo o 12 až 256 znacích. Uschovej ho odděleně od počítače. Po aktualizaci je zámek vypnutý, dokud ho sám nenastavíš.

| Profil | Odemčení | Výchozí nečinnost | Co se stane při zamčení |
| --- | --- | --- | --- |
| Standardní | Místní heslo nebo zvolené Windows Hello | 15 minut | Místnosti zůstanou připojené, oznámení ztichnou. |
| Zvýšený | Windows Hello | 5 minut | BitWave odpojí všechny místnosti a zavře zobrazenou historii. |
| Maximální | Windows Hello | 1 minuta | Jako Zvýšený. Uzamkne se i při zavření do oznamovací oblasti. |

- Interval 1 až 60 minut se počítá od posledního vstupu v relaci Windows. Zapnutý zámek platí i při novém spuštění. Pro okamžité uzamčení použij **Ctrl + Shift + L** nebo **Zamknout nyní**. Pokud zkratku obsadila jiná aplikace, nastavení na to upozorní.
- Zamčení Windows, přepnutí uživatele a uspání ukončí hovor, snímání mikrofonu, sdílení obrazovky i zvuk sdíleného okna. Tato ochrana funguje i při vypnutém zámku BitWave. Přenos po návratu zapni ručně. Po obyčejném výpadku internetu zůstává automatická obnova zachovaná.
- Při odpojení zámkem se po odemčení obnoví jen uložené místnosti s povolenou obnovou. Rozepsaný text uložených místností se při úspěšné ochraně pomocí DPAPI uchová v paměti do návratu či ukončení procesu. Před zamčením dokonči práci v dočasných místnostech.
- Při aktivním zámku si změna ochrany, správa klíčů, změna přístupu k místnosti a práce se zálohou znovu vyžádají ověření. Po neúspěchu Hello nabídne **Obnovit přístup místním heslem** jen při samostatně potvrzené nedostupnosti Hello. Obnova nastaví Standardní profil s heslem. Samotné zrušení dialogu k obnově nestačí.
- Ikona u hodin ukazuje aktivní mikrofon a sdílení. Při zapnutých oznámeních o příchodu se dozvíš i o novém členovi, který může přijímat obraz. Při sdílení celého monitoru zůstane jeho jméno v oznámení skryté. V Zabezpečení můžeš nastavit ukončení přenosu po 1, 5 nebo 15 minutách bez ostatních členů. Platí i při delším výpadku sítě. Výchozí volba je vypnuto.
- Kopírovanou pozvánku BitWave označí pro vynechání z historie a synchronizace schránky Windows. Ve výchozím stavu se ji pokusí vymazat po 30 sekundách nebo při zamčení a ukončení. Novější obsah ponechá. Jiné aplikace mohou mezitím obsah přečíst.
- Zámek chrání přístup přes rozhraní aplikace. Místní soubory nadále chrání DPAPI účtu Windows. Zámek nebrání programu běžícímu pod stejným účtem v přístupu k datům a nepřidává šifrování historie vázané na TPM. Podrobnosti a rozsah testů najdeš v souboru `docs/overeni-0.64.0.md` ve zdrojovém archivu.

## Plynulost sdílení obrazovky v 0.63.0

- Při 60 FPS může enkodér převzít nový snímek až 2 ms před plánovaným termínem. Další termíny drží původní rytmus. Po delší pauze se staré snímky nedohánějí.
- Pravidelný klíčový snímek počká na nový obraz, pokud se plocha stále mění. Nehybná plocha se dál obnovuje přibližně jednou za sekundu. Požadavek na opravu má přednost. Enkodér počítá i snímky, na kterých GPU ještě pracuje.
- Při překreslení ovládacích prvků v celoobrazovkovém HDR se už úspěšně zobrazený snímek nekopíruje znovu. Když je výstup obsazený, aplikace naplánuje další pokus.
- Pro 4K HDR při 60 FPS potřebuješ dostatečně rychlý zdroj, GPU s podporou AV1 10 bitů a dostatečnou propustnost sítě. Měření a omezení najdeš v souboru `docs/overeni-0.63.0.md` ve zdrojovém archivu.

## Aktualizace veřejných místností v 0.62.1

- Když se při opakovaném zápisu do DHT vrátí přesně stejná podepsaná nabídka, BitWave ji považuje za uloženou. Nepřepisuje ji a neprodlužuje její platnost. Starší nabídka ani jiná nabídka se stejným časem nepřepíše aktuální obsazenost.
- Test živého přenosu okna při spuštění čeká na skutečný snímek. Test NAT počítá s jedním automatickým opakováním zápisu a ověřuje načtení druhým klientem i přenos zprávy přes QUIC.
- Výsledky specializovaných testů jsou ve zdrojovém archivu v souboru `docs/overeni-0.62.1.md`.

## Soukromí a obnova přenosu v 0.62.0

- Při sdílení celého monitoru skryje BitWave v nových oznámeních jména, texty zpráv i názvy místností ze všech karet. Platí to také pro příchody a odchody a po dobu čekání na diváky. Po skončení sdílení platí tvoje původní volby. Při sdílení jediného okna se nastavení oznámení nemění.
- Otevřený chat, oznámení jiných aplikací a oznámení už předaná Windows mohou na sdíleném monitoru zůstat viditelná. Pro sdílení jediné aplikace vyber její okno.
- V novém profilu jsou náhledy zpráv vypnuté. Vlastní uložené nastavení zůstává zachované. Změnu najdeš v **Nastavení → Oznámení a pohyb**.
- Když ztlumíš zvuk sdíleného okna, BitWave si volbu pamatuje v dané místnosti i po návratu z jiné karty, změně vysílajícího nebo ztrátě spojení. Platí do ručního zapnutí zvuku nebo opuštění místnosti. Hlasový hovor tím neztlumíš.
- Indikátor obnovy při výpadku počká na potvrzení účasti. Pokud nikdo nesleduje tvůj přenos, horní lišta upozorní, že snímání dál běží. Sdílení lze kdykoli zastavit.
- Přehled kontrol a omezení najdeš ve zdrojovém archivu v souboru `docs/overeni-0.62.0.md`.

## Obnovení hovoru a sdílení v 0.61.0

Od 0.64.0 má před obnovením přednost zámek aplikace nebo Windows, uspání počítače a volitelný časový limit sdílení bez dalších členů. Po těchto událostech je potřeba ukončený přenos spustit ručně.

- Při výpadku internetu nebo změně sítě nech BitWave běžet. Jakmile se účastníci znovu spojí, hovor a sdílení pokračují v původní místnosti, i když máš otevřený jiný chat nebo je okno skryté u hodin.
- Mikrofon zůstane ztlumený, pokud jsi ho ztlumil před výpadkem nebo během něj. Se zapnutým mikrofonem tě ostatní po obnovení zase uslyší. V režimu **Push to Talk** se hlas přenáší jen při držení zkratky.
- Při ztrátě posledního diváka se pozastaví kódování AV1. Původní zdroj zůstává otevřený a BitWave dál snímá jeho aktuální obsah. Po návratu diváka obnoví obraz klíčovým snímkem a u sdíleného okna pokračuje i dříve zapnutý zvuk aplikace.
- Během výpadku můžeš zavěsit, ukončit sdílení nebo opustit místnost. Tato rozhodnutí platí i po obnovení spojení. Pokud sdílené okno zavřeš, BitWave sám nepřejde na jinou obrazovku. Při chybě zařízení nebo ztrátě přístupu do místnosti může být potřeba přenos znovu spustit ručně.
- Po úplném ukončení a novém spuštění aplikace se podle nastavení obnoví připojení k místnostem. Hovor a sdílení pak spustíš sám.

## Obnova spojení v 0.60.0

- Při výpadku internetu nebo přechodu mezi sítěmi nech BitWave běžet. Po probuzení počítače se od 0.64.0 řídí opětovné připojení také zvoleným profilem zabezpečení. Obnova platí pro všechny otevřené místnosti, i pro chaty na pozadí a při skrytí aplikace do oznamovací oblasti. Vybraná karta a rozpracované zprávy zůstanou na místě.
- Při ztrátě posledního spojení se v místnosti může zobrazit **Obnovuji spojení…**. BitWave krátce zkouší poslední známé adresy, s rostoucími odstupy mezi pokusy. Po 90 sekundách tyto dočasné kontakty zahodí. Vyhledávání členů dál pokračuje přes dostupné cesty. Při změně sítě BitWave znovu prověří i povolené záložní cesty TCP.
- Chat v uložené místnosti se sdílenou historií můžeš používat offline. Po návratu spojení se historie dosynchronizuje. Ostatní uvidí zprávy, až se s nimi podaří navázat spojení. Pro režim **Jen zprávy od připojení** dál platí jeho omezení.
- Stav internetu hlášený Windows slouží jako podnět k obnovení síťových cest. Funkční spojení v LAN může pokračovat i při výpadku internetu. BitWave nezačne sám nový hovor ani nové sdílení obrazovky. Při ztrátě trasy může mít probíhající přenos výpadek.
- Volba **Po restartu obnovit připojení** platí pro příští spuštění aplikace. Během aktuální návštěvy se obnovují i dočasné místnosti bez ukládání. **Opustit místnost** ukončí pokusy o připojení. Při zneplatnění přístupu potřebuješ novou pozvánku.

## Obnovení místností v 0.59.0

- Při ukončení nech otevřené chaty, do kterých se chceš vrátit. Při dalším spuštění, i do oznamovací oblasti, se BitWave připojí ke všem těmto místnostem. Zachová pořadí karet, přezdívku v každé místnosti a poslední vybraný chat. Mikrofon, hovor ani vysílání obrazovky se nespustí.
- **Opustit místnost** vyřadí danou kartu z příštího startu. Místní historie zůstane dostupná. Křížek okna jen skryje aplikaci do oznamovací oblasti. Pro úplné ukončení použij nabídku ikony u hodin.
- V **Nastavení místnosti** můžeš vypnout **Po restartu obnovit připojení** a změnu uložit. Volba platí pro tuto místnost i při dalším ručním připojení. **Tuto návštěvu neukládat** vynechá aktuální návštěvu i z obnovy. Obnovení veřejné místnosti obnoví i její nabídku v LAN a DHT.
- Při přechodu ze starší verze se převezme původní volba automatického otevření jedné místnosti. Ostatní uložené místnosti otevři jednou ručně. Neplatné přístupy BitWave přeskočí. Nedostupnost jedné místnosti nezastaví připojování ostatních.
- Seznam karet se ukládá průběžně do souboru `%LOCALAPPDATA%\OzvenaP2P\rooms.tabs` chráněného účtem Windows přes DPAPI. Obsahuje identifikátory a pořadí místností, výběr karty a vypnuté obnovy. Přístupy i přezdívky pocházejí z místního seznamu místností. Seznam karet není součástí přenosných záloh.

## Více připojených místností v 0.58.0

1. V otevřeném chatu klikni vlevo dole na **+ Přidat místnost** nebo na **+** ve sbaleném panelu. Můžeš otevřít uloženou místnost, přijmout pozvánku, vyhledat veřejnou místnost nebo vytvořit novou.
2. Mezi připojenými místnostmi přepínáš v levém panelu. Delší seznam posuneš kolečkem myši. Na úvodní obrazovce zůstávají otevřené místnosti ve spodní liště. Opětovné otevření stejné místnosti vybere už otevřený chat.
3. **Opustit místnost** odpojí jen zobrazenou místnost. Ostatní chaty zůstanou připojené.

Každá místnost si během přepínání drží vlastní spojení, přezdívku, rozepsanou zprávu, historii a počty nepřečtených zpráv. Zprávy přicházejí i na pozadí. Kliknutí na upozornění v aplikaci otevře odpovídající chat. Ikona u hodin ukazuje součet nepřečtených zpráv připojených místností. Koncepty se při opuštění místnosti nebo ukončení aplikace zahodí.

**Hovor a sdílení pokračují v původní místnosti** i při otevření jiného chatu nebo přehledu. Spodní lišta ukáže název původní místnosti, přepínače mikrofonu a poslechu, zavěšení nebo zastavení sdílení. Kliknutím na název se vrátíš. Při probíhajícím sdílení potvrď úpravu kvality v nastavení aplikace přes **Použít změny**, i když máš otevřený jiný chat. Globální zkratky pro mikrofon a Push to Talk patří k probíhajícímu hovoru. Pokud sdílíš celý monitor, ostatní dál vidí všechno, co se na něm objeví, včetně jiného chatu. Pro soukromí zvol při sdílení konkrétní okno.

- V jednu chvíli můžeš vést hovor a vysílat obraz jen v jedné místnosti. Před zahájením v jiné místnosti ukonči předchozí hovor i sdílení. Při hovoru či vysílání na pozadí zůstane zvukové pozadí jiného chatu ztišené.
- U skrytých místností se pozastaví místní dekódování příchozího videa. Při návratu si přehrávač vyžádá klíčový snímek. Síťová komunikace a případné předávání dat dalším členům pokračují.
- Před zapomenutím místnosti nebo zálohou ji opusť. Před obnovou zálohy nebo změnou společné identity opusť všechny místnosti.

## Vyzvánění a zvuky akcí v 0.57.0

V **Nastavení → Oznámení a pohyb → Zvuky oznámení a akcí** si vyber vyzvánění **Vlna**, **Kapky** nebo **Sonar**. Kliknutí na název změní volbu a přehraje ukázku. Tlačítkem **Poslechnout** ji přehraješ znovu.

- Vyzvánění upozorní na začátek společného hovoru v připojené místnosti, když se do něj jako první připojí jiný přítomný člen. Zazní jednou, bez automatického připojení nebo zapnutí mikrofonu. Při vstupu do probíhajícího hovoru ani při připojení dalších účastníků nevyzvání. Další vyzvánění může zaznít nejdřív po 20 sekundách.
- Zvlášť zapneš zvuky zpráv, příchodů a odchodů, svého připojení k hovoru a zavěšení, mikrofonu, poslechu a zahájení či ukončení sdílení obrazovky. Držení a uvolnění Push to Talk je tiché. Tlačítka napravo slouží k poslechu ukázek.
- Těchto 14 zvuků je v aplikaci. Používají výchozí výstup Windows a společnou hlasitost oznámení. Při 0 % ztichnou i ukázky. Volby platí pro celé zařízení v rámci tvého účtu Windows. Hlasitost hovoru a zvukové pozadí místností se nastavují zvlášť.
- Pokud byly ve starší verzi vypnuté zvuky zpráv i příchodů a odchodů, nové zvuky zůstanou vypnuté. Jinak jsou nové skupiny po aktualizaci zapnuté.

## Zvukové pozadí místností v 0.56.0

V **Nastavení → Oznámení a pohyb → Zvukové pozadí** vyber zvuk a hlasitost. Když už pozadí hraje, otevřeš nastavení také kliknutím na vlnku v místnosti. Mimo místnost můžeš zvuky vyzkoušet kliknutím na kartu nebo tlačítkem **Poslechnout**. Ukázku zastavíš tlačítkem **Zastavit** nebo zavřením záložky.

Na výběr je **Drift** (jemné tóny), **Rainfall** (déšť za oknem), **Tide** (mořský příboj), **Ember** (krb), **Grove** (les), **Orbit** (vesmír), **Brook** (potok) a **Neon** (noční město). Všech osm osmnáctisekundových smyček je součástí aplikace. Při změně se zvuky prolnou během 450 ms.

- **Všechny místnosti** určuje společnou volbu. Po nové instalaci je přehrávání vypnuté a připravený je Drift na 28 %. Po aktualizaci se zachová původní zapnutí a hlasitost Driftu.
- **Tato místnost → Výchozí** přebírá společné nastavení včetně dalších změn. Výběrem karty nebo změnou hlasitosti přepneš místnost na **Vlastní**. **Ticho** umlčí pozadí jen tady. Režim **Vlastní** obnoví poslední místní zvuk a hlasitost.
- Volba pro každou uloženou místnost zůstane i po restartu, přejmenování nebo změně hesla. BitWave ji ukládá pod účtem Windows do `%LOCALAPPDATA%\OzvenaP2P\rooms.ambience` s ochranou DPAPI. Do pozvánek a přenositelných záloh se nepřidává. Při zapomenutí místnosti se volba odstraní. V místnosti bez ukládání platí jen do odchodu.
- Zvuk hraje na zvoleném výstupu, má vlastní hlasitost 0–100 % a BitWave jej nepřidává do odesílaných dat. Při použití reproduktorů může jejich zvuk zachytit mikrofon.
- V tichém hovoru pozadí pokračuje. Jakmile začneš mluvit ty nebo někdo, koho posloucháš, hlasitost pozadí klesne k nule během 120 ms. Po 1,5 s ticha se během 1,2 s vrátí. Pozadí se ztiší i při testu mikrofonu a po celou dobu sdílení obrazovky v místnosti, včetně sdílení bez zvuku.
- Při příchodu se kolem avataru rozběhne vlna, při odchodu řádek zmizí během 180 ms. Nové zprávy se lehce vysunou. U načtené historie se přechod neopakuje. První snímek sdílení se zobrazí plynule během 240 ms.
- **Omezit pohyb** zastaví pohyb vln, pulzování a přechody. Aktivního mluvčího dál poznáš podle kroužku a textu. Při minimalizaci se animace hlavního okna pozastaví. Zvuk místnosti může dál hrát i v oznamovací oblasti.

## Aktualizační soubor BitWave.bwupdate

Od verze 0.54.1 používá BitWave název **BitWave.bwupdate**. Pro ruční aktualizaci přetáhni soubor do okna aplikace a po ověření podpisu vyber **Nainstalovat a restartovat**.

| Nainstalovaná verze | Soubor pro přetažení |
| --- | --- |
| 0.54.1 a novější | `BitWave.bwupdate` |
| 0.2.0 až 0.54.0 | `BitWave.ozupdate` ze stejného vydání |

Oba soubory mají shodný obsah a podpis. Stačí stáhnout jeden. Nová verze dál přijímá i původní příponu. Přenos aktualizací mezi členy místnosti zůstává stejný.

## Změna hesla a zneplatnění přístupu v 0.54.0

Pro správu přístupu aktualizujte všechny účastníky na verzi 0.54.0 nebo novější. Před převodem ulož zálohu místnosti a zvlášť zálohu identity vlastníka. Po změně neotvírej aktualizovaný profil starší verzí aplikace.

1. V uložené místnosti otevři **Nastavení místnosti → Zabezpečení a přístup**. Novou místnost s heslem spravuje identita zakladatele. Pro běžný provoz není nutná její přítomnost.
2. U starší soukromé místnosti `oz5-` nebo `bw1-` se nejprve domluvte na jednom vlastníkovi a dokončete synchronizaci včetně offline zpráv. Zvolený člen použije **Převést místnost pod mou identitu**. Původní síť nedokládá totožnost zakladatele. Členové si mimo BitWave ověří úplný otisk prvního vlastníka a potvrdí ho při vstupu. Dvě nezávislé migrace vytvoří odlišné větve. Staré pozvánky `oz4-` tento převod nepodporují.
3. Vlastník vybere **Změnit heslo a zneplatnit přístupy**, dvakrát zadá novou frázi a potvrdí odpojení ostatních. Při pouhém zneplatnění pozvánek může znovu zadat dosavadní heslo. Vždy vznikne nový náhodný klíč. Pokud původní heslo někdo zná, použij jinou frázi.
4. Po opětovném otevření dej **Kopírovat pozvánku**. Nový kód `bw2-` a heslo předej odděleně pouze lidem, kteří mají mít další přístup. Předávání oprávnění dál nemůže BitWave technicky zabránit. Aktuální záloha místnosti má hodnotu uloženého přístupu.
5. Pro **Převést vlastnictví** vyber připojeného člena, porovnej s ním celý otisk a potvrď převod s novým heslem. Předej mu nový kód a heslo. Předchozí vlastník zůstává řadovým členem. Pokud má přijít i o přístup, nový vlastník po synchronizaci provede další změnu hesla. Bez podpisových klíčů vlastníka nelze vydat další platnou změnu.

### Co se stane s historií

Každá epocha používá samostatný klíč pro připojení, vyhledávání a šifrování spojení. Podepsaná změna obsahuje vazbu na předchozí epochu, identitu vlastníka, otisk přístupového klíče a kontrolní bod Merkle DAG. Autor ji podepíše kombinací Ed25519 a ML-DSA-65. Identifikátor historie, původní podpisy a vazby zpráv zůstávají stejné. Nové uzly obsahují v podepsaných datech i otisk epochy.

- Kontrolní bod potvrzuje počet událostí, otisk seřazených identifikátorů a konce větví. Klient, který seznam nemá, si ho vyžádá při navázání šifrovaného spojení. Úplná místní historie se stejným kontrolním bodem se použije znovu. Při odlišné historii vznikne oddělený archiv. Původní větev je v seznamu přístupná jako **Jen historie**. Neodeslané zprávy můžeš po novém přihlášení ručně zkopírovat a odeslat znovu. Staré události mimo kontrolní bod se automaticky nepřipojí.
- BitWave před změnou dokončí zápis archivu. Informaci o poslední přijaté epoše ukládá pod účtem Windows do složky `OzvenaP2P/epochs`. Při přerušení zápisu dokončí převod uložené místnosti při dalším spuštění. Při nedostatku místa nejdřív uvolni místo a restartuj aplikaci. Nemaž soubory profilu. Známou starší pozvánku ani starší zálohu nelze použít k přepnutí zpět. Záznam o poslední epoše zůstává i po zapomenutí místnosti.
- Oznámení o rotaci dostávají právě připojení členové spravované místnosti. Při odpojení, ztrátě oznámení, prvotní migraci nebo na čistém počítači mohou lidé se starými údaji dál otevřít původní větev. Neuvidí provoz nové epochy. Dříve stažená data nelze vzdáleně smazat. Současné změny z více kopií stejné identity mohou vytvořit konflikt. Prováděj změny na jednom zařízení.
- Pozvánka obsahuje šifrovaný řetězec změn. U migrace se před zadáním hesla zobrazí otisk prvního vlastníka. Počítej s přibližně 8 tisíci znaky na epochu a předej vždy celý kód. Tato verze podporuje nejvýše 128 epoch v řetězci a kontrolní bod pro rotaci nejvýše 16 777 216 událostí. Tyto meze omezují změnu přístupu. Zprávy se kvůli nim nemažou.

## Heslo pro soukromé místnosti

1. Vyber **Vytvořit → Soukromá** a zapni **Heslo**. Klikni na **Pokračovat k heslu**, zadej dvakrát stejnou frázi a vyber **Vytvořit s heslem**. Použij alespoň 12 znaků bez započtení okrajových mezer. Při zadání záleží i na mezerách.
2. Zkopíruj pozvánku `bw2-` a heslo předej jinou cestou. Příjemce s BitWave 0.54.0 nebo novějším vloží kód do **Pozvánka**, zadá heslo a vybere **Odemknout a připojit**. Heslo se ověří místně před připojením. Kopírování pozvánky funguje i po návratu bez hesla.
3. Po běžné návštěvě zůstane přístup uložený pod účtem Windows pomocí DPAPI. BitWave heslo místnosti neukládá. **Tuto návštěvu neukládat** zabrání uložení nového přístupu. Již uložený přístup odebereš zapomenutím místnosti. Heslo při vstupu nezamyká místní historii.
4. **Záloha místnosti** (`.wrroom`) přenáší i odemčený přístup. Kdo získá soubor a samostatné heslo zálohy, může po obnově vstoupit bez hesla místnosti. Zálohu i přístup k účtu Windows proto chraň.

Pozvánka obsahuje náhodný klíč místnosti zašifrovaný pomocí AES-256-GCM. BitWave odvodí šifrovací klíč z hesla přes PBKDF2-HMAC-SHA256 s náhodnou solí a 600 000 iteracemi. Držitel pozvánky může zkoušet hesla offline, proto vyber dlouhou jedinečnou frázi. Uschovej si ji pro další členy. Původní heslo nelze zobrazit ani obnovit. Vlastník se zachovaným přístupem může vydat nové.

Heslo je při založení soukromé místnosti volitelné. Veřejné místnosti a původní pozvánky k nepřevedeným místnostem fungují dál. Před aktualizací si ponech zálohu profilu. Po uložení chráněné místnosti neotevírej tentýž profil ve starší verzi, která nový druh záznamu nezná.

## Vyhledávání a obsazenost v 0.52.0

V záložce **Najít** můžeš hledat podle názvu i místní přezdívky místnosti. **Volné** vyfiltruje plné místnosti a místnosti bez odezvy. **Odezva** seřadí naměřené hodnoty od nejnižší. Posun na konec seznamu požádá o další výsledky. Při filtrování můžeš použít **Hledat dál**. Hledání pracuje s načtenými záznamy.

- Katalog se při zaplnění dělí na další větve. Původní strop 96 veřejných místností odpadá. Kapacita místnosti zůstává 10 lidí.
- Otevřený seznam kontroluje viditelné veřejné místnosti přes QUIC. Protistrana může vidět tvoji IP adresu už při vyhledávání. Kontrola nepřipojuje uživatele do chatu, neodesílá přezdívku ani klíč osobní identity. **Neověřeno** znamená nabídku bez čerstvého měření. **Bez odezvy** znamená opakované neúspěšné přímé dotazy. Místnost za NAT může být stále dostupná při běžném připojení.
- Pro nové automatické vyhledávání aktualizuj klienty na 0.52.0. Verze 0.51.0 používá jiný katalog a jiné LAN nabídky. Pozvánky, místní názvy i historie zůstaly ve stejném formátu.

## Soukromé a veřejné místnosti v 0.51.0

- **Soukromá** je výchozí. Vstup vyžaduje pozvánku. Staré místnosti a pozvánky zůstávají soukromé. Dříve předané pozvánky platí dál.
- **Veřejná** vyžaduje název. Členové ji nabízejí v místní síti a přes internet v DHT. V **Najít** zvol **Vstoupit**. Připojení je bez schválení až pro 10 lidí včetně zakladatele. Pro společné vyhledávání musí mít účastníci stejnou generaci katalogu.
- U veřejné místnosti počítej s tím, že se může připojit kdokoli. Při výchozím sdílení historie může číst i dostupné starší zprávy a přílohy. Pokud chceš starší obsah vynechat, při založení zapni **Jen zprávy od připojení**. Účastníci P2P mohou vidět tvoji IP adresu a poznat tvoji identitu podle veřejného klíče.
- Typ, veřejný název a pravidlo historie se po založení nemění. V nastavení můžeš změnit název ve svém seznamu. Pro změnu okruhu členů založ novou místnost.

## Přečtené zprávy v 0.50.0

- Každá uložená místnost si pamatuje, kam jsi dočetl. Po návratu se chat otevře u první nepřečtené zprávy. Zelené číslo v seznamu **Moje místnosti**, na kartě **Najít** i v levém panelu místností ukazuje počet zbývajících zpráv. Při více než 999 zprávách najeď na číslo myší.
- Počet v každé místnosti vychází z místně dostupných zpráv. Zprávy z doby nepřítomnosti přibudou po připojení a synchronizaci historie se členy místnosti. U místností bez sdílené historie se starší zprávy od ostatních nestahují.
- Přečtení se zaznamená podle poslední zobrazené zprávy v aktivním chatu nebo v místním prohlížeči historie. Zprávy doručené na pozadí zůstávají nepřečtené. Tvoje vlastní zprávy, reakce, připnutí a úpravy počet nezvyšují. Smazáním nepřečtené zprávy se počet sníží.
- Při prvním otevření po aktualizaci se původní místní historie považuje za přečtenou. BitWave ukládá pozici čtení a identifikátory nepřečtených zpráv do souboru `%LOCALAPPDATA%\OzvenaP2P\rooms.read` chráněného Windows DPAPI. Tyto údaje zůstávají v profilu Windows, ostatním členům se neposílají ani nejsou součástí záloh místností. Volba **Tuto návštěvu neukládat** uložený stav nemění. Zapomenutí místnosti ho odstraní.

## Hledání, připnuté a nepřečtené zprávy v 0.49.0

- Lupa nebo **Ctrl + F** otevře vyhledávání podle textu zprávy, popisku přílohy nebo aktuálního jména autora. Velikost písmen nerozhoduje. Dotaz zůstane na zařízení. Hledá se v místní historii otevřené místnosti, včetně starších stránek. Zprávy, které mají zatím jen ostatní členové, se do výsledků dostanou až po stažení.
- Kliknutím na výsledek přejdeš ke zvýrazněné zprávě. Výsledky se načítají od nejnovějších po 24. Hledat a prohlížet připnutí můžeš i v místní historii bez připojení.
- Najeď na zprávu a klikni na špendlík. Připnuté zprávy zobrazíš špendlíkem v záhlaví místnosti. Opětovné kliknutí na špendlík u zprávy odebere tvoje připnutí. Dokud ji má připnutou alespoň jeden člen, zůstane v seznamu.
- Připnutí se synchronizuje jako podepsaná reakce 📌. Počítá se do limitu čtyř vlastních emoji mimo rychlou nabídku u jedné zprávy. Také dřívější reakce 📌 se zobrazí jako připnutí. Smazáním zprávy zmizí i připnutí.
- Když čteš starší zprávy nebo máš okno na pozadí, první novou zprávu označí oddělovač **Nepřečtené zprávy**. Kliknutím na počet nových zpráv se k ní vrátíš. Po dočtení na konec oddělovač za čtyři sekundy zmizí.

## Přehlednější chat v 0.48.0

- Zprávy stejného autora, které následují po sobě nejvýš po pěti minutách, sdílejí jméno a profilový obrázek. Čas zůstává u každé zprávy. Systémové oznámení, smazaná zpráva nebo změna dne skupinu ukončí.
- V chatu i uložené historii uvidíš oddělovače **Dnes**, **Včera** a u starších zpráv místní datum.
- Najeď na konkrétní bublinu. Smajlík otevře reakce, šipka připraví odpověď. U vlastních upravitelných zpráv najdeš také tužku a koš. Smazání musíš ještě potvrdit. Místní prohlížeč historie zůstává jen pro čtení.

## Sjednocené rozhraní v 0.47.0

- Vlevo otevřeš uložené místnosti, obnovu ze zálohy nebo nastavení. Kliknutím na číslo verze vedle loga otevřeš aktualizace.
- Vpravo vyber **Vytvořit**, **Pozvánka** nebo **Najít**. U soukromé místnosti je název volitelný a zůstává u tebe.
- Hvězdička připne místnost. V chatu můžeš přes připnuté místnosti přepínat, pokud máš připnutou i jinou místnost. Ikona disku vedle hvězdičky otevře zálohu.
- Seznam členů ukazuje účast v hovoru, ztlumení a sdílení obrazovky. Najeď na člena pro podrobnosti o jeho spojení. Štít pod názvem místnosti otevře její nastavení.
- Vpravo v poli pro zprávu najdeš obrázky a GIFy, emotikony a odeslání. Při sdílení uvidíš rozlišení, snímkovou frekvenci a datový tok. Další statistiky zobrazíš najetím na řádek pod ovládáním videa.

## Přehlednější nastavení v 0.46.1

V levém menu vyber jednu z devíti stránek. Místnost je dostupná jen po připojení. Uprav v ní jméno, obrázek nebo název ve svém seznamu a potvrď změny tlačítkem **Uložit** ve spodní liště. Rozbalením **Podrobnosti zabezpečení** zobrazíš ověření jednotlivých spojení.

V části **Zvuk** vybereš mikrofon a reproduktory, nastavíš jejich hlasitost a spustíš pětisekundový test. Úroveň potlačení ruchu a další filtry se ukládají automaticky. Technické volby najdeš v části **Síť uzlů → Pokročilé možnosti**. Dříve uložená nastavení zůstávají platná.

## Novinky v 0.46.0

### Automatické spojení přes TCP i bez UDP

1. Všichni členové před vstupem do místnosti v **Nastavení → Síť uzlů** zapnou **Povolit záložní spojení přes dobrovolný uzel**. Pole **Vlastní TCP uzly** ponechají prázdné. Volba je výchozím nastavením vypnutá a po změně se uloží. Ruční seznam má vždy přednost a BitWave jej nerozšiřuje o veřejné kontakty.
2. Otevři místnost a v **Síti uzlů** počkej, až počet veřejných TCP uzlů v pozvánce dosáhne alespoň jednoho. Potom v místnosti vyber **Kopírovat pozvánku**. Klient 0.46.0 přidá až tři právě připojené veřejné uzly včetně otisků jejich TLS klíčů. Soukromé adresy z nastavení se do pozvánky nepřidávají.
3. Kamarádovi s blokovaným UDP stačí na verzi 0.46.0 vložit tuto pozvánku a mít odchozí TCP 42541 ke společnému uzlu. Pokud lze otevřít UDP socket, přímá cesta dostane při vstupu se známým kontaktem přibližně pět sekund náskok. Pokud UDP otevřít nelze, TCP se zkusí hned. Připojit se může až deset členů.
4. V **Nastavení → Síť uzlů → Podrobnosti připojení → Topologie spojení** označuje **Auto · TCP 1** první místní spojení s automaticky nalezeným uzlem. Číslování se může mezi členy lišit. Při výpadku pomohou další společné uzly. Jeden připojený uzel sám o sobě nezaručuje dostupnost dalších členů.

**Odkud se bere první adresa** — Při dostupném UDP ji může BitWave najít přes BitTorrent Mainline DHT. Bez UDP ji vezme z pozvánky nebo z místní paměti kontaktů dané místnosti. Při založení nové ukládané místnosti může zkusit také poslední veřejné uzly z jiné místnosti. Žádný pevný centrální server se nepřidává. Na čistém profilu bez UDP a bez použitelné adresy v pozvánce nelze první uzel najít. Požádej připojeného člena o novou kopii pozvánky. Totéž platí, pokud jsou všechny kontakty nedostupné nebo uzly po restartu změnily klíč.

**Platnost a soukromí** — Kontakty v pozvánce platí sedm dní. Starší kód dál odkazuje na stejnou místnost a její historii. Rozšíření neověřuje totožnost odesílatele. Pozvánku přijímej od známého člena a předávej ji soukromě. Ověřené kontakty pro opětovné připojení chrání Windows DPAPI v souboru `tcp-relays.dpapi`. Aplikace využívá nejvýše 64 záznamů starých až sedm dní, při zápisu odstraňuje starší a při zapomenutí místnosti smaže její záznam. Dočasná návštěva tuto paměť nepoužívá. Připojení prozradí veřejnému uzlu IP adresu, dočasný identifikátor, příslušnost ke skupině na daném uzlu, čas a objem provozu. Ověřování členů a šifrování obsahu probíhá dál mezi klienty.

**Další kontakty přes TCP** — Veřejný uzel 0.46.0 nabídne na žádost až čtyři adresy ze své veřejné skupiny v DHT. Klient k tomu UDP nepotřebuje. Uzly 0.45.0 mohou dál zprostředkovávat spojení, ale další adresy nenabídnou. Klient z doporučení vyzkouší nejvýše šest různých veřejných IPv4 adres na TCP 42541 za relaci a udržuje nejvýše tři spojení současně. Kontakty zařadí do pozvánky až po úspěšné registraci. Při prvním kontaktu bez známého otisku jde o důvěru při prvním použití. Samotné doporučení nezaručuje důvěryhodnost provozovatele.

Uživatel, který chce nabídnout vlastní uzel ostatním, zvolí **Zveřejnit adresu a spustit uzel**. Volba **Spustit TCP uzel bez zveřejnění v DHT** slouží pro domluvené adresy. Takový uzel nepřijme automatickou skupinovou registraci. Samotné nezveřejnění neomezuje přístup k ručně zadané adrese.

## Ruční TCP uzly a další síťové funkce od 0.44.0

### Skupinový TCP relay a výpadek uzlu

1. Pro ručně zadané adresy stačí verze 0.44.0 nebo novější. Pozvánka `oz5-` i historie zůstávají platné. Starý režim párování 0.43 a nový skupinový režim se navzájem nevidí.
2. Na dostupném počítači otevři **Nastavení → Síť uzlů → Provoz vlastního TCP uzlu → Spustit TCP uzel bez zveřejnění v DHT**. Pro zálohu spusť další uzel na jiném počítači. Uzly potřebují příchozí TCP 42541. Spuštění je ruční. Nezveřejněná služba poslouchá na všech IPv4 rozhraních a může ji využít kdokoli, kdo se dostane na port. Pro soukromé použití omez přístup ve své síti.
3. Před vstupem do místnosti všichni povolte **Povolit záložní spojení přes dobrovolný uzel** a zadejte stejný seznam jedné až tří adres oddělených čárkou. Například `192.168.1.20:42541,192.168.1.21:42541` označuje dva uzly v LAN. Lze použít i doménu s IPv4. Při výpadku DNS zadej číselné adresy. Klientům stačí odchozí TCP ke společnému uzlu.
4. Otevři místnost nebo pozvánku. Každý člen se zaregistruje u všech zadaných uzlů i při přímém spojení, aby se mohli připojit členové bez UDP. Příchozí uživatel dá přímému spojení přibližně pět sekund náskok. Když nelze otevřít UDP socket, zkusí TCP hned. Místnost propojí až deset klientů. Každá dvojice má vlastní vnitřní relaci QUIC. Klient se po výpadku uzlu pokouší znovu připojit.
5. V **Nastavení → Síť uzlů → Podrobnosti připojení → Topologie spojení** vidíš cestu z tohoto počítače ke každému členovi. Číslo TCP odpovídá pořadí adres v místním seznamu. Odezva a ztráty se vztahují k vnitřnímu spojení, vnější TCP může ztráty skrýt za delší odezvu. Upload je odhad z odeslaných bajtů QUIC po odečtení hlášených ztrát za interval. Zahrnuje i další provoz BitWave a neměří volnou kapacitu celé přípojky.

Se zadanými adresami aplikace nevybírá cizí uzel mimo seznam. Pokud v síti nefunguje UDP, nefunguje ani běžné vyhledání přes LAN a DHT. Připojení TCP se aktivuje při otevření místnosti.

Zadané uzly vidí IP adresy, dočasné identifikátory spojení, příslušnost ke stejné skupině na uzlu, časy a objem provozu. Každý uzel dostává tyto údaje i při pohotovostním spojení. Provozovatel může omezit provoz. Adresa sama neověřuje provozovatele. Pozvánka a soukromé klíče se uzlu neposílají. Aplikace dál vyžaduje ověření uvnitř QUIC a šifrování obsahu. Nová vrstva nemá nezávislý audit.

### Výběr cesty a video

- U zadaných uzlů se průběžně měří odezva mezi dvojicemi přes jednotlivé uzly. Při výpadcích odpovědí nebo plných frontách dostane přednost spolehlivější cesta. Malé rozdíly nevyvolávají přepínání. Při změně uzlu se zachová vnitřní spojení, pokud je dostupná jiná cesta včas. U přeposílání přes člena se hodnotí oba úseky.
- Přímá cesta má přednost. Pokud je dlouhodobě výrazně horší než dostupný zadaný uzel, klienti si po několika měřeních mohou potvrdit přechod na TCP. Po přechodu znovu zkoušejí přímou cestu. Přechod mezi přímým spojením a TCP může krátce přerušit přenos.
- Členové si přes řídicí spojení předávají odhady odesílání a kvality cest. Hlášení jsou informativní, závisí na protistraně a po pěti sekundách se přestanou používat. Vysílající rozděluje snímky podle naměřeného přenosu, odezvy, ztrát a zahlcení u pomocníků.
- **Přizpůsobit datový tok síti až do nastaveného limitu** zohledňuje i přetížení diváků při přeposílání. Jeden společný enkodér snižuje cíl při zhoršení a při stabilizaci jej zvyšuje. Pro dobrovolný uzel se dělí orientační rozpočet 24 Mb/s počtem spojení přes uzly. Celý uzel sdílí 32 Mb/s mezi relacemi. U 4K proto preferuj přímé spojení.

### Vlastní síťové služby

V **Nastavení → Síť uzlů** lze uložit až čtyři servery STUN ve tvaru `host:port`, až osm vstupních uzlů DHT ve tvaru `IPv4:port` a povolit mapování UDP. Adresy odděl čárkou. U klienta mají přednost proměnné prostředí `OZVENA_STUN` a `OZVENA_DHT_BOOTSTRAP`. Vypnutí STUN zajistí hodnota `off`. Volby se ukládají při zavření nastavení. Provoz vlastního vstupního uzlu Mainline DHT na **UDP 42542** se spouští ručně a je nezávislý na TCP relay. Uzel obsluhuje také požadavky jiných uživatelů sítě Mainline. Vlastní vstupní kontakt sám o sobě neodděluje síť od veřejné DHT.

Volitelné mapování UDP je standardně vypnuté. V místnosti oz5 požádá aplikace soukromou výchozí IPv4 bránu o dočasné mapování hlavního UDP portu přes [PCP](https://www.rfc-editor.org/rfc/rfc6887.html) a při nedostupnosti zkusí [NAT-PMP](https://www.rfc-editor.org/rfc/rfc6886.html). Žádá 120 sekund, obnovuje pronájem a při běžném ukončení se pokusí mapování uvolnit. Router může nastavit jinou dobu. Mapování nezaručuje dostupnost přes další NAT. Při ručním `OZVENA_PUBLIC_ADDR` se nespouští. Pravidla firewallu zůstávají beze změn.

## Změny v 0.42.0

**Automatické připojení je zapnuté bez dalšího nastavování.** Vytvoř místnost nebo otevři pozvánku. Pod **Nastavení → Síť uzlů** uvidíš zjištěný síťový adaptér, druh IPv4 a dostupnost IPv6. U otevřené místnosti s pozvánkou oz5 najdeš také stav STUN, DHT a počty přímých spojení a spojení přes prostředníky.

- BitWave sleduje aktivní adaptéry, jejich adresy a brány přibližně každé čtyři sekundy, když je potřebuje. Směrování přenechává Windows včetně VPN. Zobrazený adaptér je orientační, systém může pro konkrétního člena použít jinou cestu.
- Po změně adaptéru, přidělených adres nebo po delší pauze obnoví vyhledávání LAN, kontakt v DHT a mapování UDP přes STUN. Začne znovu hledat členy a zkoušet přímé spojení. Při výpadku se může přenos krátce přerušit. Uloženou místnost můžeš dál používat offline.
- **Překlad UDP portu** znamená, že STUN pozoroval jiný port než klient. Samotné zachování portu nedokazuje příchozí dostupnost. Privátní IPv4 sama o sobě nepotvrzuje CGNAT. Stav kontaktu v DHT popisuje zápis kontaktu, skutečnou cestu ukazuje až spojení s dalším členem.
- Jestli se dva lidé nedokážou spojit přímo a chybí další člen, oba mohou před vstupem povolit **Povolit záložní spojení přes dobrovolný uzel**. Souhlas zůstane uložený i po restartu. Vlastní veřejný uzel se automaticky nespouští. Při zablokovaném odchozím UDP nemusí fungovat ani vyhledání uzlu v DHT.
- Aplikace nemění firewall ani VPN. Od 0.44.0 lze výslovně povolit dočasné mapování portu routerem. Ručně zadané proměnné prostředí pro UDP port, externí adresu, STUN a DHT zůstávají platné. Při změně sítě zkontroluj hlavně ručně zadanou veřejnou adresu.
- Síťový protokol a formát historie se nemění. Pro použití automatické detekce na všech zařízeních aktualizuj každé z nich.

## Změny v 0.41.0

- **Bezpečnější uložení historie.** BitWave zapíše změny do dočasného souboru na stejném disku, požádá Windows o dokončení zápisu a ověří obě kopie kontrolního bodu. Platnou generaci eviduje dvakrát. Po přerušení dokončí rozpracovanou kompakci při dalším otevření místnosti. Když stav nelze ověřit, další zápis se zastaví. Rozpracované zprávy od posledního úspěšného uložení se při výpadku mohou ztratit.
- **Volné místo.** V **Nastavení → Úložiště** porovnej po přeměření dostupnou kapacitu s odhadem pro převod místnosti. BitWave před kompakcí požaduje dvojnásobek velikosti archivu plus 64 MiB a kontroluje kapacitu i během převodu. Po uvolnění místa místnost znovu otevři a řádně zavři. Odhad nezaručuje dostupnost místa po celou dobu zápisu.
- **Kontrola zálohy.** Před nahrazením předchozího souboru BitWave obnoví novou zálohu do dočasného profilu, v dalším procesu ji znovu načte a porovná otisk se zdrojem. Počítej s časem na kontrolu a prostorem na disku se zálohou i ve složce dočasných souborů Windows.
- **Trvalá kompakce zůstává dobrovolná.** Pokud potřebuješ uchovat původní podpisy, ponech ji vypnutou. Před zapnutím ulož ověřenou zálohu na jiný disk. Obě místní kopie sdílejí stejný disk. Porucha celého disku je může připravit o data současně.
- Síťový protokol a formát zálohy zůstávají kompatibilní s verzí 0.40.0. Pro zkušební obnovu a porovnání otisků použij na obou počítačích verzi 0.41.0 nebo novější.

## Přechod z 0.39 a starších verzí na 0.40 a novější

**Aktualizuj všechny členy místnosti.** Pro přechod z 0.39 použij místní soubor BitWave.ozupdate nebo nový instalační balíček. Přímé i přeposílané spojení mezi těmito verzemi má odlišný protokol. Pozvánky a identity zůstávají platné. Před prvním otevřením doporučujeme zálohu profilu. Převedený archiv už neotevírej ve starší verzi.

- **Skupiny po 32 událostech** vznikají automaticky pro jednu místnost, identitu a zařízení. Počítají se zprávy, odpovědi, úpravy, smazání i změny reakcí. Registrace zařízení, odvolání klíče a staré záznamy pouze s Ed25519 přeruší rozpracovanou skupinu. Události ostatních členů mohou přicházet v libovolném pořadí mezi nimi. Nedokončené skupiny zůstávají podepsané jednotlivě.
- **Trvalá kompakce je experimentální a ve výchozím stavu vypnutá.** Nový formát dosud neprošel nezávislou bezpečnostní kontrolou. Před zapnutím opusť místnost a ulož si šifrovanou zálohu .wrroom. V **Nastavení → Úložiště** můžeš zapnout **Trvale komprimovat ověřené skupiny ve všech uložených místnostech**. Volba platí pro tento počítač. Každou místnost zpracuje BitWave při jejím řádném zavření. Převod velké historie může prodloužit ukončení a potřebuje volné místo na dočasnou kopii.
- **Nevratný krok** odstraní z pracovního archivu 32 původních autorských podpisů ML-DSA-65 po přechodu na společný hybridně podepsaný kořen. Pozdější vypnutí volby původní podpisy neobnoví. Zůstává možnost ověřit, že autor potvrdil obsah ve skupině. Původní individuální postkvantový podpis pak nelze samostatně předložit. Odstranění souborů nezaručuje fyzické přepsání úložiště a netýká se starých exportů ani kopií u ostatních členů.
- **Ověření jedné zprávy** používá její původní ID, individuální podpisy Ed25519 autora i zařízení, index listu, pět sousedních otisků a certifikát skupiny. Ostatních 31 zpráv příjemce nepotřebuje. Při začleňování do DAG navíc ověří závislosti a pořadí zařízení. Důkaz příslušnosti sám o sobě nedokládá úplnost historie ani čas odeslání.
- **Přenos historie a zálohy** sdílejí opakované certifikáty v rámci jedné dávky. Nové zprávy se stále podepisují jednotlivě. Člen může ověřovat i předávat kompaktní záznamy, když je jeho vlastní trvalá kompakce vypnutá. V místnosti bez sdílené historie se staré skupiny nepřenášejí. Záloha .wrroom ve formátu 4 zachová dostupný typ důkazu. Import podporuje formáty 1 až 4.
- **Nastavení → Úložiště** zobrazuje počet trvale seskupených skupin a logickou úsporu podpisů. Tlačítko **Přeměřit** načte také velikosti souborů před a po posledním úspěšném převodu. Výsledek závisí na velikosti historie a přílohách.

## Ukládání příloh

V **Nastavení → Úložiště** můžeš upravit dobu uchování a limit přijatých příloh. Volby se ukládají do místního profilu a platí samostatně pro každou otevřenou uloženou místnost.

- Výchozí úklid uvolňuje přijaté obrázky a GIFy po **90 dnech od stažení**. Při překročení **5 GiB** uvolní nejdříve stažené přílohy, dokud se jejich objem nevejde do limitu. Spouští se po otevření místnosti a při jejím používání. Tlačítko **Optimalizovat podle limitů** použije stejné podmínky i při vypnuté automatice.
- Přehled přijatých a vlastních příloh počítá oddělitelné přílohy nového formátu. Tlačítko **Přeměřit** načte velikosti souborů místnosti včetně starších zpráv, indexů, segmentů, kontrolních bodů a jejich místní kopie. Celá historie může přesáhnout 5 GiB. Soubory ostatních místností, klíče profilu a exportované zálohy jsou mimo tento přehled.
- Úklid ponechá vlastní přílohy, text, reakce, přesnou velikost a otisk přílohy i podpisy. Staré zprávy mají podepsané přímo bajty přílohy, takže jim úklid přílohu ponechá. Odvolání zařízení dál slouží k zastavení dalších zápisů z daného zařízení. Staré podpisy zůstávají ověřitelné.
- V chatu použij **Znovu stáhnout přílohu**. V místnosti se sdílenou historií musí být online jiný člen s kopií. Starší stránky lze načíst i při listování. BitWave ověří autorství, místnost, velikost a otisk obsahu. Bez dostupné kopie nelze data obnovit. Záloha po úklidu obsahuje pouze místně dostupné přílohy.
- Nová zpráva, odpověď, úprava i smazání mají vždy vlastní uzel DAG. Autor podepíše jednou oběma klíči uzel s otiskem zprávy a zařízení připojí svůj podpis. Po uložení přesně stejného uzlu do grafu se místní zpráva odkazuje na jeho podpis. Při načtení se původní zpráva znovu sestaví a ověří. Staré soubory se odstraňují po zápisu a ověření nového kontrolního bodu. U zpráv z předchozích verzí zůstávají zachovány oba původní záznamy.

## Hybridní podpisy od verze 0.36.0

**Aktualizuj všechna zařízení.** Přímá spojení i vnitřní relace přes oba druhy prostředníků vyžadují nový protokol. Pozvánky zůstávají platné. Starší klienti se navzájem stále mohou spojit v oddělené skupině.

### Přechod na novou verzi

1. Zavři staré klienty a ponech si zálohu profilu. Spusť BitWave 0.54.0 nejdřív na jednom počítači. Při prvním použití identity nebo vytvoření zálohy doplní BitWave ke stávajícímu Ed25519 nezávislý klíč ML-DSA-65. Přibude i klíč ke každé starší identitě uchované pro úpravy. Identifikátor, autorství, názvy místností i zařízení zůstanou zachované.
2. V **Nastavení → Identita → Záloha** ulož novou šifrovanou zálohu **.wridentity**. Záloha před verzí 0.36 neobsahuje ML-DSA-65 a nedokáže obnovit tutéž dvojici klíčů.
3. Na dalších počítačích před připojením nebo otevřením uložené historie obnov tuto novou zálohu. Při automatickém připojování je nejdřív vypni ve staré verzi. Dvě samostatné migrace téhož starého klíče vytvoří rozdílné postkvantové klíče. BitWave při neshodě odmítne propojení i přepsání klíče.
4. V **Nastavení → Identita → Kontakty a zařízení** porovnej s kontaktem celý společný bezpečnostní otisk obou klíčů přes jiný důvěryhodný kanál. Tím potvrdíš i dříve ověřený kontakt. Automatické zapamatování první platné dvojice nedokládá totožnost člověka. Při konfliktu se spojení odmítne.

### Co podpisy chrání

- BitWave vyžaduje současně Ed25519 i [ML-DSA-65 podle FIPS 204](https://csrc.nist.gov/pubs/fips/204/final). Oba podpisy pokrývají stejná data se značkou protokolu a oběma veřejnými klíči. Kombinace vychází z [principu dvojího ověřování NIST](https://csrc.nist.gov/Projects/post-quantum-cryptography/faqs). Jde o vlastní formát BitWave bez nezávislého bezpečnostního auditu.
- Identita podepisuje vazbu na konkrétní místnost, zařízení, síťový identifikátor a materiál exportovaný z aktuální relace TLS. Součástí je zvláštní podpis zařízení Ed25519. Hybridní podpisy mají i nové zprávy včetně příloh, odpovědi, úpravy, smazání, reakce, profilové záznamy, odvolání zařízení, nové uzly DAG a místní kontrolní body. Mediální pakety chrání šifrování relace. Jednotlivé snímky nebo zvukové pakety podpis ML-DSA nenesou.
- Staré podpisy, identifikátory zpráv a původní bajty uzlů se nemění. U nových uzlů se počítá identifikátor z hlavičky, obou veřejných klíčů a deterministických podpisů. Náhodnost podpisu ML-DSA tak nemění identifikátor stejné události. Ověření podpisu je povinné i u opakovaného uzlu. Nový podepsaný kontrolní bod zahrnuje dosavadní graf, seznam obsahových stránek a profilové záznamy.
- Zprávy označené **archiv Ed25519** mají původní úroveň ověření autorství. Při přenosu historie odesílatel navíc podepíše seznam otisků a délek oběma klíči. K převzetí dosud neznámého starého obsahu jiného autora musíš nejdřív ověřit otisk předávajícího kontaktu v této místnosti. Ověření znamená, že mu důvěřuješ jako zdroji staršího archivu. Oprava místního segmentu přijímá jen přesné dříve uložené identifikátory. Staré podpisy nemohou prodloužit již hybridně podepsanou větev.
- Jednotlivý podpis ML-DSA-65 zabírá 3 309 bajtů. Od verze 0.37 využívá zpráva přímo podpis svého uzlu DAG. Síť a přenosné zálohy používají soběstačné záznamy. V místním profilu se ověřené veřejné klíče sdílejí přes složku **identity-keys** pod **%LOCALAPPDATA%\OzvenaP2P**. Tuto složku uchovávej společně s archivem. Obsahuje i zapamatované veřejné klíče z návštěv bez ukládání zpráv. Soukromé klíče chrání Windows DPAPI.
- Při synchronizaci se velikost dávek řídí počtem uzlů a počtem bajtů. Ověřování velkých dávek probíhá na pracovních vláknech. Zprávy i podpisy archivovaných segmentů se načítají postupně. Úplná kontrola při otevření rozsáhlého grafu může trvat déle.

## Povinné šifrování obsahu od verze 0.35.0

**Aktualizuj všechny účastníky před připojením.** I ve staré místnosti je vyžadována nová verze protokolu. Při přechodu ze starší verze předej každému podepsaný soubor BitWave.ozupdate nebo nový instalační balíček. Mezi verzemi 0.39 a 0.40 nelze přenést aktualizaci přes místnost. Původní pozvánky, místní historie, přezdívky, podpisy zpráv i Merkle DAG zůstávají platné. Dokud někdo používá původní verzi, může s jinými staršími klienty tvořit samostatnou skupinu.

- Každá dvojice účastníků šifruje obsah před odesláním přes QUIC pomocí [ChaCha20-Poly1305](https://www.rfc-editor.org/rfc/rfc8439#section-2.8). Týká se to zpráv, úprav, reakcí, profilů, požadavků na historii, příloh včetně GIFů, mikrofonu, sdíleného zvuku i snímků AV1. Vstupní profil se dešifruje a ověří ještě před přidáním člena. Přenos bez šifrování obsahu nelze povolit.
- BitWave kombinuje tajemství místnosti s materiálem z [exportéru TLS 1.3](https://www.rfc-editor.org/rfc/rfc8446#section-7.5) pomocí [HKDF-SHA-256](https://www.rfc-editor.org/rfc/rfc5869). Každé nové spojení má čerstvé klíče, oddělené podle směru a účelu. Zprávy a obraz používají pořadová čísla v rámci spolehlivého proudu. Poškozený záznam přenos ukončí. Zvuk má vlastní čítač a okno 128 paketů pro změny pořadí. Příjemce zahodí opakované nebo neověřené pakety. Každý požadavek na stažení zprávy a jeho odpověď jsou vázané na číslo proudu QUIC.
- Přenos přes prostředníka používá vnitřní spojení obou koncových členů. Cizí dobrovolný uzel nemá klíče k obsahu. Členové místnosti jsou oprávnění příjemci. Při rozdělení přenosu obrazu může divák ověřit podepsaný snímek a znovu jej zašifrovat pro další diváky. Osoba s pozvánkou a případným heslem se může připojit a získat dostupnou historii podle nastavení místnosti. Pozvánku uchovávej v soukromí.
- Místní uložené zprávy a přílohy dál chrání Windows DPAPI, exportované zálohy AES-256-GCM. Šifrování přenosu nezakrývá obsah před přihlášeným uživatelem, příjemcem ani povolenými náhledy v oznámeních. Velikost paketů, časy a síťové adresy mohou být viditelné. Nový formát šifrování obsahu zatím nemá nezávislý bezpečnostní audit.

## Zabezpečení spojení od verze 0.34.0

- Každé spojení QUIC v BitWave vyžaduje hybridní výměnu klíčů **X25519MLKEM768** v TLS 1.3. Platí to pro přímé spojení, spojení přes člena místnosti, tunel přes dobrovolníka i spojení po vyhledání v LAN. Aplikace po navázání ověří skutečně vyjednanou skupinu v obou směrech. Pokud chybí nebo je jiná, spojení odmítne. Návrat ke klasické výměně není možný.
- **Klikni na štít pod názvem místnosti** nebo otevři **Nastavení místnosti**. Čísla udávají počet místně ověřených spojení z celkového počtu ostatních členů v seznamu. O samotě se zobrazuje **Šifrování povinné**. Při výpadku cesty se může krátce ukázat **Obnova**.
- Zelené **PQ · Šifrováno** znamená, že všechna tvoje spojení prošla kontrolou a u případných dalších dvojic hlásí hybridní přenos oba konce. Fialové **PQ u mě** znamená, že všechna místní spojení prošla kontrolou, ale u některých jiných dvojic chybí shodná hlášení. Klienti je posílají přes ověřené spojení přibližně po čtyřech sekundách. Po 12 sekundách bez obnovení přestanou platit. Výpověď jiných klientů o jejich vzájemném spojení nelze nezávisle ověřit. Nikdy nenahrazuje místní kontrolu.
- Pro **dobrovolný uzel** potřebují obě koncová zařízení BitWave 0.40.0 nebo novější. Samotnému prostředníkovi mimo místnost stačí verze 0.34.0. Starší párování přes otevřené TCP se nepoužívá. Přístup k původním veřejným relayům Iroh rovněž závisí na podpoře hybridní výměny.
- Aktualizace nadále používají samostatný podpis vydavatele ECDSA P-256. Stav štítu nezahrnuje vyhledávací provoz DHT, STUN, vysílání LAN ani ověření skutečné osoby za přezdívkou.

## Profilové obrázky od verze 0.33.0

- V otevřené místnosti vyber **Nastavení místnosti → Vybrat obrázek…**, zkontroluj náhled a stiskni **Uložit**. Fotku později vyměníš přes **Změnit obrázek…**. Volbou **Odebrat → Uložit** vrátíš iniciálu.
- V každé místnosti můžeš mít jiný obrázek. Změnu uvidí účastníci s verzí 0.33.0 nebo novější v seznamu členů a u všech tvých zpráv včetně starších stránek historie. Při mluvení zůstává kolem fotky pulzující kroužek.
- Vyber PNG, JPEG nebo GIF do 3 MiB, nejvýše 4096 px na stranu a 12 Mpx celkem. Z GIFu se použije první snímek. BitWave pošle jen barevné body kruhového výřezu ze středu o průměru 64 px. Původní soubor i jeho metadata zůstanou v počítači.
- Změnu i odebrání podepisuješ samostatně pro danou místnost. Přezdívka a obrázek mají nezávislé verze. Obsah a podpisy původních zpráv i Merkle DAG zůstávají beze změny. Místní historie a šifrovaná záloha uchovávají poslední ověřený stav pro nejvýše 1 024 klíčů s obrázkem nebo záznamem o odebrání.
- Ve sdílené historii mohou obrázek nebo jeho odebrání předat i ostatní po tvém odchodu. V režimu **Jen zprávy od připojení** každý klient odesílá pouze profil svého aktuálního klíče. Ostatní si mohou ponechat starší kopii. Po uložení profilových obrázků používej pro tento archiv i zálohy verzi 0.33.0 nebo novější.

## Aktuální přezdívky v historii od verze 0.32.0

- Po změně přezdívky uvidíš nové jméno u dřívějších zpráv, obrázků, odpovědí a citací v téže místnosti. Platí to i pro zprávy načítané při posouvání nahoru a pro místní historii bez připojení. Po najetí na jméno uvidíš původní jméno při odeslání a veřejný klíč autora.
- BitWave vybírá jméno podle celého veřejného klíče a místnosti. Shodné jméno dvou lidí nestačí k přiřazení zprávy. Pokud jsou dostupné starší podpisové klíče z této místnosti, přezdívku pro ně aplikace také podepíše. U zpráv bez odpovídajícího ověřeného záznamu zůstává jméno při odeslání.
- Přezdívka má vlastní záznam podepsaný klíčem identity a zařízení. Podpis zahrnuje místnost, oba veřejné klíče, jméno a verzi. Vítězí novější podepsaná verze. Při shodě rozhodne jméno a klíč zařízení. Zprávy, jejich podpisy a identifikátory ani uzly Merkle DAG se při přejmenování nemění.
- Místní kontrolní bod a šifrovaná záloha místnosti uchovávají poslední ověřené přezdívky. Ve sdílené historii mohou záznam předat i ostatní po odchodu autora. V režimu **Jen zprávy od připojení** posílá klient výhradně záznam svého současného klíče. Starší verze 0.31.0 umí změnit jméno v seznamu členů, k aktualizaci historie potřebuje každý čtenář verzi 0.32.0 nebo novější. Po převodu místního archivu jej neotevírej ve starší verzi.

## Změna přezdívky za běhu od verze 0.31.0

- V otevřené místnosti zvol **Místnost → Moje přezdívka v této místnosti → Uložit**. Nové jméno se po potvrzení ostatními klienty zobrazí všem bez odpojení. Hovor i sdílení obrazovky pokračují.
- Jméno může mít 1 až 24 znaků. Obsazené jméno nelze použít ani se změněnou velikostí písmen. Při současné volbě stejného jména mohou oba pokusy skončit odmítnutím.
- Všichni připojení členové musí mít alespoň verzi 0.31.0. Pokud některý člen změnu odmítne, neodpoví do pěti sekund nebo se během potvrzování změní spojení, zůstane původní přezdívka. Stačí pokus zopakovat po ustálení spojení.
- Při návštěvě bez ukládání se na tomto počítači nové jméno neuloží. Ostatní členové mohou uchovat vlastní kopii. Jinak se uloží pro další připojení do této místnosti včetně automatického startu. V ostatních místnostech zůstávají přezdívky stejné.

## Jedna identita od verze 0.30.0

- **Nastavení → Identita → Moje identita** zobrazí tvůj veřejný klíč. BitWave používá stejný klíč pro nové zprávy ve všech místnostech. Lidé, kteří ho porovnají, tě poznají i pod různými přezdívkami. Platí to i při návštěvě bez ukládání.
- Před přechodem z WaveRoom doporučujeme vytvořit zálohu identity. Po přechodu si ulož novou zálohu **.wridentity** a používej ji na všech svých zařízeních. Obnov ji před prvním připojením na novém počítači. Starší verzi na stejném profilu po převodu nespouštěj.

## Trvalé místnosti od 0.29.0

- **Návrat do místnosti.** Otevři položku v seznamu **Moje místnosti**. Stačí i původní pozvánka oz5. Se zapnutým ukládáním můžeš otevřít chat i jako jediný člen, bez zakladatele a bez přístupu k internetu. Při výpadku sítě musí Windows stále umožnit aplikaci vytvořit místní síťový socket. U starších pozvánek oz4 a dočasných návštěv zůstává původní připojování.
- **Offline** znamená, že nemáš spojeného dalšího člena. Text, obrázky, úpravy, smazání i reakce se ukládají do místního podepsaného archivu. Při chybě zápisu aplikace zastaví další podepisování. Pokud jsi zvolil **Jen zprávy od připojení**, zprávy vytvořené o samotě zůstanou jen u tebe. Pro pozdější doručení zvol při založení **Sdílenou historii**.
- **Synchronizuji historii** se zobrazuje při přenosu změn. BitWave hledá dostupné členy stejné místnosti na LAN a přes DHT i po otevření. Oddělené skupiny se mohou propojit po obnovení dosažitelné cesty. Klienti porovnají konce větví Merkle DAG, ověří podpisy a návaznosti a sloučí změny. Při návratu k místní historii si vyžádají i nové položky mimo poslední stránku. Při prvním připojení se starší obsah dál stahuje během listování. Pro plnou funkčnost používejte všichni 0.45.0.
- **Online** označuje spojení s dalším členem. Doručení vyžaduje, aby se alespoň dvě kopie místnosti v určitém okamžiku propojily. Po vypnutí všech počítačů zůstávají kopie na disku. Pozvánka umožní obnovit spojení, sama žádné zprávy neobsahuje. Platí limit 10 současně připojených členů. Počet uložených místností už není omezen na deset. Zůstávají ochranné limity souborů a úložiště identity.
- **Hvězdička** připne místnost do levého panelu. Otevři **Nastavení místnosti** pro změnu místního názvu a ikony, kterou může tvořit symbol nebo až tři znaky. Přepnutím do jiné připnuté místnosti hovor ani sdílení neukončíš. Pokud sdílíš celý monitor, ostatní dál uvidí i nově otevřený chat.
- **Po restartu obnovit připojení** je pro každou připojenou místnost ve výchozím stavu zapnuté. Opuštěné místnosti se automaticky neotevřou.

### Záloha místnosti

1. Opusť místnost, v seznamu klikni na ikonu disku **Zálohovat místnost** a zvol samostatné heslo s alespoň 12 znaky. Soubor .wrroom obsahuje i soukromou pozvánku. Nikomu ho neposílej, pokud mu nechceš předat přístup.
2. Záloha obsahuje místní název, ikonu, připnutí, ověřený graf a lokálně dostupné zprávy a přílohy. Zatím nestažený obsah v ní není. Pro zachování autorství zálohuj samostatně také **Identitu**. Na novém zařízení obnov nejprve Identitu.
3. Na počítači se zdrojovou historií po uložení zvol **Kopírovat otisk**. Na druhém počítači spusť **Obnovit ze zálohy místnosti → Ověřit bez přidání…** po zadání hesla. Vyber soubor .wrroom a porovnej celý otisk i počty zpráv, událostí a trvalých skupin. Při neshodě uchovej původní profil i předchozí zálohu a zastav další převody.
4. Pro skutečný import otevři dialog znovu, zadej heslo, klikni na **Obnovit…** a vyber soubor. Obnova zkontroluje data a podpisy, nepřepíše existující místnost a nezapne automatické připojování. Před prvním podpisem po obnově vznikne nový klíč zařízení. Původní záloha může obsahovat i obsah smazaný později, chraň ji stejně jako živou historii.
5. Pokud se obnova přeruší při přesunu souborů, uvolni potřebné místo a znovu vyber stejnou zálohu. BitWave ověří její obsah a dokončí přesun. Složky s rozpracovanou historií ručně nemaž.

## Spuštění přenosné verze

1. Rozbal celý ZIP do nové složky včetně podsložky `current`. Spusť jednou `BitWave.exe` z hlavní složky. Při běžném startu se po vstupu do aplikace krátce zobrazí „Spouštím aplikaci…“. Další spuštění má obnovit běžící okno i z oznamovací oblasti.
2. Pokud se nic neukáže, poznamenej si čas kliknutí a po chvíli otevři přes Win + R soubor `%LOCALAPPDATA%\OzvenaP2P\start.log`. Obsahuje časy, verzi, číslo procesu a kroky startu. Obsah chatu a pozvánky se do něj nezapisují.
3. Pokud se v danou dobu nezapsal žádný řádek, mohl se zdržet už spouštěč nebo systémová kontrola. Příčinou může být i nemožnost zápisu. Ověř úplnost rozbalení a případná upozornění v historii ochrany Windows. Bezpečnostní ochranu nech zapnutou. Časy v protokolu začínají až vstupem do hlavního programu.

## Chat, upozornění a běh na pozadí

BitWave je nový název aplikace WaveRoom (dříve Ozvěna). Spouštěj **BitWave.exe**. Při aktualizaci se zachovají pozvánky, místnosti, historie, podpisové klíče a nastavení. Interní identifikátor balíčku zůstává `Ozvena` a místní data zůstávají ve složce OzvenaP2P. Před přesunem přenosné verze vypni automatický start ve staré složce. V nové složce ho můžeš opět zapnout.

- **Křížek okno skryje. Zapnutý mikrofon, hovor i sdílení obrazovky zůstávají aktivní.** Pokud chceš přestat vysílat, nejdřív vypni mikrofon a ukonči sdílení. Kliknutím na ikonu BitWave u hodin se vrátíš do aplikace. Pravým tlačítkem otevřeš nabídku **Ukončit BitWave**. Pokud se ikonu nepodaří vytvořit, křížek aplikaci ukončí.
- Tvoje zprávy jsou vpravo, zprávy ostatních vlevo. Při čtení starších zpráv se k novým dostaneš tlačítkem s počtem nepřečtených zpráv. Ten se ukazuje i v titulku okna a u ikony s červenou tečkou. Po zobrazení konce chatu v aktivním okně se počítadlo vynuluje.
- Na novou zprávu, příchod a odchod člena upozorní krátký panel v aktivním okně. Na pozadí se použijí oznámení Windows s volitelným náhledem zprávy. Kliknutím na oznámení přejdeš na konec chatu. Zobrazení může omezit režim Nerušit nebo nastavení Windows.
- Při příchodu zazní stoupající dvojice tónů, při odchodu klesající. Používají výchozí zvukový výstup Windows. V nabídce ikony lze zvlášť vypnout upozornění a zvuky příchodů a odchodů. Volby z nabídky ikony se také ukládají.
- Pulzující kroužek kolem profilu reaguje na hlasitost místního mikrofonu a přijímaného hlasu během hovoru. Dlouhodobý hlasitý hluk může kroužek také rozsvítit.

## Historie místnosti, obrázky a GIFy

**Pozvánku sdílej jen s lidmi, kterým důvěřuješ.** Kdo ji má, může se připojit a předat ji dál. Ve veřejné místnosti může stejný přístup získat kdokoli i bez pozvánky. Volba historie se určuje při založení místnosti a později ji nelze změnit.

- **Sdílená historie** platí ve výchozím stavu i pro dosavadní místnosti. Nový člen získá dostupné starší zprávy a obrázky.
- **Jen zprávy od připojení** vyžaduje stejnou verzi protokolu jako sdílená historie. Aplikace neposílá staré texty ani přílohy. Změny popisků a textů odesílá jen těm, kterým v daném spojení nabídla originál. Po návratu se neobnoví zprávy z doby nepřítomnosti. Vlastní místní archiv zůstává dostupný. Podepsaná metadata grafu se synchronizují i v tomto režimu, včetně veřejných klíčů, typů událostí, otisků, vazeb a informací o smazání. Kdo už obsah získal, může ho předat dál i mimo aplikaci.

- Smajlík u psaní zprávy nabízí 32 rychlých voleb i tlačítko **Emoji Windows**. Při psaní lze přímo stisknout **Win + tečka**. Chat používá barevné písmo Segoe UI Emoji přes DirectWrite a Direct2D. Dostupné obrázky znaků závisí na verzi Windows.
- Vyber ikonu obrázku nebo přetáhni soubor PNG, JPEG či GIF do okna chatu. Zkontroluj náhled a případný popisek a potvrď **Odeslat**. Odesílá se původní soubor včetně případných metadat, například GPS souřadnic. Název souboru ani cestu BitWave do zprávy nepřidává. Kliknutím na přijatý obrázek ho zvětšíš.
- Limit přílohy je 3 MiB, maximálně 4 096 pixelů na stranu a celkem 12 megapixelů. Animace má nejvýše 180 snímků, v součtu 36 megapixelů před zmenšením a 6 megapixelů po zmenšení náhledu. Při více velkých animacích může aplikace snížit počet přehrávaných snímků. Náhledy se dekódují v paměti. Aplikace sama neotvírá odkazy a nepoužívá externí katalog GIFů.
- **Od 0.28.0 uložená historie nemá hranici 128 zpráv ani 12 MiB na místnost.** Starší zprávy načteš posunem nahoru nebo tlačítkem **Starší zprávy**. Dolů lze listovat stejným způsobem nebo přes **K nejnovějším**. Jedna stránka má nejvýše 24 zpráv a 4 MiB podepsaných dat. Při listování se na opačném konci zprávy uvolňují z okna chatu. Toto okno drží nejvýše 72 položek a 12 MiB původních příloh. Dekódované náhledy mají vlastní mezipaměť až 48 MiB. Přenosy, zpracování obrázků, indexy a graf zabírají další paměť.
- **Listování přes síť je k dispozici od verze 0.28.0.** Ve sdílené místnosti se při připojení vymění otisky poslední stránky. Další obsah se vyžádá při listování od dostupných členů přes QUIC. Offline jsou k dispozici jen místně uložené zprávy. DHT historii neukládá. Když už žádný člen nemá kopii, zprávy zahozené starší verzí nelze obnovit.
- Při prvním připojení s ukládáním se starý archiv převede. Před aktualizací můžeš při vypnutém BitWave zálohovat celou složku %LOCALAPPDATA%\OzvenaP2P. Převedený archiv neotevírej ve starší verzi. V podsložce .posts jsou šifrované stránky indexu .list a zprávy s přílohami v souborech .body nebo .ref. Soubory .ref vyžadují odpovídající podepsaný uzel v místním grafu. Potřeba místa na disku roste s historií.
- Nad staršími zprávami je označení **historie**. Opětovné načtení uložené zprávy počet nepřečtených nezvyšuje. Najeď na jméno pro datum a veřejný podpisový klíč. Každý záznam má podpis odesílatele vázaný na místnost, čas, jméno, text i přílohu. Přezdívku a čas volí klient. Podpis nezaručuje občanskou totožnost, správnost hodin, úplnost historie ani trvalé vlastnictví přezdívky po odpojení.
- Historie je uložená samostatně pro každou místnost v `%LOCALAPPDATA%\OzvenaP2P\chat`. Chrání ji [Windows DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata) pod tvým účtem. Programy spuštěné pod stejným účtem ji mohou číst. V seznamu uložených místností otevřeš místní kopii ikonou hodin i bez připojení k místnosti. Zapomenutí místnosti smaže také její místní historii. Přidání další místnosti starší záznamy nemaže.
- **Tuto návštěvu neukládat** vynechá uložení místnosti, přezdívky a místní historie během dané návštěvy. Použije tvoji trvalou identitu a dočasný klíč zařízení. Při prvním použití se samotná identita uloží i v tomto režimu. Během návštěvy se pro obsah zpráv udržuje dočasná mezipaměť do 768 položek a 16 MiB. Další stránky ve sdílené místnosti lze znovu vyžádat od dostupných členů. Upozornění Windows mohou dál zobrazit obsah zprávy podle nastavení. Smazání místní kopie nesmaže kopie ostatních. V místnosti se sdílenou historií mohou při dalším připojení jejich klienti zprávy znovu poslat.

### Odpovědi, reakce a změny zpráv

- Akce se objeví při najetí na zprávu. Celou nabídku otevřeš pravým tlačítkem na bublině nebo kliknutím na čas zprávy. Vyber **Odpovědět**, případně přilož obrázek a odešli. Kliknutí na citaci posune chat na původní zprávu, pokud je v načtené části chatu. Citace přebírá aktuální text podle identifikátoru zprávy.
- Reakci z rychlé nabídky přidáš jedním kliknutím. Přes **Emoji Windows** můžeš vybrat a potvrdit další znak včetně podporovaných kombinací. Vlastní reakce jsou zvýrazněné. Kliknutím na stejnou reakci ji odebereš. Jeden klíč může použít až čtyři další emoji mimo rychlou nabídku u jedné zprávy. Uchovává se nejvýše 32 sad reakcí na zprávu.
- **Upravit** mění vlastní text nebo popisek. **Smazat** po potvrzení nahradí zprávu podepsanou informací o smazání, odstraní přílohu a reakce a skryje text v citacích. Zachované odpovědi ostatních se nemění. Označení smazání má přednost před staršími kopiemi, dokud je součástí uchovávané historie. Úplné vymazání u offline klientů, ze záloh a mimo aplikaci nelze zaručit.
- Na zprávy z verze 0.24 můžeš reagovat a odpovídat. Jejich původní soukromé klíče se neukládaly, takže je nelze upravovat ani mazat.
- Pro synchronizaci historie, příloh, reakcí a změn potřebují všichni verzi **0.40.0 nebo novější**. Uloženou historii po migraci neotevírej ve starší verzi. Reakce se slučují samostatně pro každý podpisový klíč. Opravy zpráv a stažené změny nezvyšují počet nepřečtených zpráv.

## Identita

Otevři **Nastavení → Identita**. Soukromé klíče chrání Windows DPAPI v profilu Windows. Každá místnost má vlastní historii, oprávnění k přístupu a klíč zařízení pro pořadí událostí. Pozvánky, historii a obsah jiných místností samotný veřejný klíč nezpřístupňuje.

- **Přechod z WaveRoom** zachová jako společný klíč první dosavadní klíč podle řazení místních identifikátorů místností. U prázdného profilu vznikne nový klíč. U starých profilů z verze 0.25 se převezme první načtený klíč archivu. Zbylé klíče zůstanou pro úpravy a mazání starších vlastních zpráv. Původní podpisy se nepřepisují. Reakce se dál rozlišují podle klíče. Starší klient nemusí přímou změnu zprávy podepsané původním klíčem přijmout, doporučujeme aktualizaci všech členů.
- **Moje identita** umožní veřejný klíč zkopírovat. Zapomenutí místnosti ho nezruší. Po zapomenutí jedné místnosti můžeš zvlášť odstranit její starší podpisový klíč. Trvalé odstranění celé identity vyžaduje odpojení, zapomenutí všech místností a potvrzení. Odstraní i starší klíče a kontakty. Zálohy zůstávají.
- **Důkazy** ověří oba podpisy kódů wrl1- z WaveRoom. V nových místnostech porovnej společný bezpečnostní otisk.
- **Kontakty a zařízení** umožňuje v otevřené místnosti ověřit společný otisk obou klíčů přes jiný důvěryhodný kanál. Ověření se váže na místnost a klíč. U známého jména s jiným klíčem se zobrazí varování. Zařízení se v grafu objeví při první podepsané akci. Odvolání jiného vlastního zařízení platí pro konkrétní klíč u klientů, kteří záznam přijali. Pokud má někdo klíč identity nebo použitelnou zálohu, může založit další zařízení. V takovém případě založ novou místnost a pozvánku předej bezpečným kanálem.
- **Záloha** ukládá oba soukromé klíče identity, starší podpisové klíče a ověřené kontakty do souboru **.wridentity**. Zvol jedinečné heslo alespoň o 12 znacích. Uschovej ho zvlášť. Pro obnovu stačí první pole a **Obnovit ze souboru** po odpojení. Obnova přijme i zálohy WaveRoom. Do existujícího profilu lze sloučit jen zálohu se stejným společným klíčem. Nově přidané místnosti dostanou nové klíče zařízení. Pozvánky, zprávy a soukromé klíče zařízení nejsou součástí zálohy. Bez původních klíčů nebo zálohy s heslem nelze získat autorství zpět. Záloha používá [ring](https://docs.rs/ring/latest/ring/aead/struct.LessSafeKey.html), AES-256-GCM a PBKDF2-HMAC-SHA256 se 600 000 iteracemi, náhodnou solí a jednorázovou hodnotou pro každý export.

### Merkle DAG

Každá místnost má vlastní graf podepsaných událostí. Záznam obsahuje otisk obsahu, klíče, čítač, předchozí záznam zařízení a odkazy na známé větve. Identita ho od verze 0.36 podepisuje Ed25519 i ML-DSA-65. Zařízení přidává podpis Ed25519. Ověřené spojení QUIC je s těmito klíči svázané podpisy. Členové si přes P2P předávají otisky konců větví a stahují chybějící části. V DHT se historie ani klíče identit nepublikují. Hlas a video zůstávají mimo graf.

V **Nastavení → Identita → Historie** porovnej po synchronizaci otisk s jiným členem. Shoda znamená stejné konce ověřených větví. Sama nedokládá dostupnost všech příloh ani úplnost historie. Podepsané zprávy a reakce se ověřují také samostatně a mohou dorazit před grafem. Starší zprávy nemusejí mít záznam v grafu. Při stejné revizi dvou úprav rozhoduje otisk podepsané zprávy. Nová revize rozpor uzavře. Podepsané smazání zabrání návratu staré kopie i po vyřazení zprávy z archivu. Při dvojím podepsání různých událostí se stejným čítačem se spojení s daným zařízením pozastaví.

### Automatická kompakce od verze 0.27.0

Pro nové i existující pozvánky pokračuje graf za původní hranici 16 384 událostí. Převod uloženého archivu proběhne při připojení. Před aktualizací si při vypnuté aplikaci můžeš zálohovat složku OzvenaP2P v místních datech účtu Windows. Záloha identity sama historii neobsahuje. Převedený archiv neotvírej ve starší aplikaci.

### Jak se ověřuje skupina

Každá skupina má 32 listů v pořadí čítače zařízení. List má otisk SHA-256 z bajtu 0 a původního ID uzlu. Vnitřní vrchol má otisk SHA-256 z bajtu 1 a levého a pravého potomka. Oddělení listů od vnitřních vrcholů vychází z [RFC 9162, oddílu 2.1](https://www.rfc-editor.org/rfc/rfc9162.html#section-2.1). Identita podepíše verzi formátu, místnost, oba klíče Ed25519, první pořadové číslo, počet a kořen pomocí Ed25519 a ML-DSA-65. Zařízení přidá vlastní podpis Ed25519. Pořadí souborů na disku se do podpisu nepromítá.

Po otevření místnosti klient postupně podepisuje odpovídající starší skupiny, pokud má původní klíče. Při odvolání nebo rozporu zařízení nové důkazy pro toto zařízení nevytváří ani nepřijímá od členů. Dříve uložené důkazy lze dále ověřit. Člen, který důkaz přeposílá, nemůže nahradit autora vlastním podpisem.

Vratné skupiny používají původní podpisy v souboru .ml32 chráněném Windows DPAPI. Trvalý převod vynechá odvolaná a konfliktní zařízení. Nejprve ověří originály a jednotlivé důkazy. Přepočítá fyzické otisky změněných záznamů, ověří obsah a znovu přehraje graf ze samostatné pracovní kopie. Porovná původní stav DAG včetně řetězce ID, konců větví a revokací. Pak ověří publikované objekty, přepne podepsaný kontrolní bod a jeho kopii, potvrdí novou generaci a znovu ověří archiv. Teprve poté uvolní nahrazené soubory. Soubor .prune umožňuje dokončit úklid při příštím otevření po výpadku. Soubory archivu nemaž ručně.

Při opravě segmentu používá klient ověřený index ID. Pokud jsou dostupné i místní podklady pro důkazy, lze stejný segment sestavit od člena, který má ještě původní podpisy. Výsledek musí souhlasit s přesným otiskem z kontrolního bodu. K obnově poškozeného souboru .ml32 u vratných skupin potřebuješ původní podpisy nebo zálohu, která je obsahuje.

### Kontrolní body a obnova

- **Nastavení → Identita → Historie** zobrazuje počet aktivních událostí, uzavřených segmentů, zbývající přenos a případné chyby. Po každých 4 096 ověřených událostech se uzavře segment s původními podpisy. Během zápisu může být dočasně v paměti více segmentů. Aplikace uchovává v paměti i indexy, stav revizí, reakcí, smazání a poslední čtený segment. Jejich velikost s historií roste.
- **Uložení** probíhá na pracovním vlákně. Ve složce chat patří k místnosti soubor .dpapi, kontrolní otisk .pin, záložní kopie .mirror a složka .dag se segmenty .seg, indexy .idx a případnými původními podpisy .ml32. Jednotlivé části ručně nemaž ani nepřenášej samostatně. Data chrání DPAPI pod účtem Windows. Soubor .dirty označuje relaci, která zatím nebyla řádně ukončena. Po přerušení se při novém připojení vymění klíč zařízení, aby se neopakovalo pořadové číslo. Společný klíč identity zůstává stejný.
- **Kontrolní bod** obsahuje generaci, otisk předchozího bodu, seznam a otisky segmentů, aktivní konec historie, konce větví, poslední čítače a otisky zařízení, odvolání a důkazy rozporných podpisů. Podrobné stavy úprav, reakcí a smazání se odvodí přehráním podepsaných záznamů. Při načtení se kontrolují podpisy, závislosti a shoda odvozeného stavu s údaji kontrolního bodu. První synchronizace a start s rozsáhlou historií proto trvají déle.
- **Přenos** mezi klienty 0.40 posílá chybějící podepsané hlavičky v dávkách. Při shodném začátku historie lze navázat od posledního ověřeného místa. Při rozdílném pořadí větví může klient přehrát i již známou část. Každý člen ověřuje podpisy nezávisle. Otisk konců větví lze porovnat mezi členy i při rozdílném uspořádání souborů. Síťový kontrolní bod cizího člena se nepřebírá jako důvěryhodný stav.
- **Obnova** využije shodnou záložní kopii kontrolního bodu. Při chybějícím či poškozeném segmentu a dostupném ověřeném indexu si připojený klient vyžádá původní záznamy od dalších členů. Podepisování se obnoví až po ověření otisku opraveného segmentu a přehrání grafu. Když chybí také potřebný index nebo kopii nikdo nemá, použij vlastní platnou zálohu. Při chybě zápisu uvolni místo a znovu se připoj. Poslední změny před pádem nemusely být zapsány.
- **Celkový počet událostí nemá pevný limit.** Zůstává omezení 128 současných konců větví, rozpočty velikosti souborů, síťových dávek a neověřených závislostí. Diskový archiv roste s počtem událostí. V režimu bez ukládání zůstává graf jen v paměti. Kompakce neobnovuje staré texty nebo obrázky. Obnovení celého profilu na starší konzistentní kopii ani zamlčení neznámé větve jedinou protistranou nelze zjistit pouze z místních dat.

## Nastavení

Na úvodní obrazovce je **Nastavení** vlevo dole. V místnosti ho najdeš nahoře vedle pozvánky. Stejné okno otevřeš pravým tlačítkem na ikoně u hodin přes **Nastavení BitWave**. Tlačítka v místnosti otevřou přímo příslušnou záložku.

**Nastavení místnosti** má samostatné okno. Otevřeš ho ikonou nastavení vedle názvu chatu, štítem pod názvem nebo tlačítkem s typem místnosti ve spodní liště. V záhlaví vidíš název právě upravované místnosti. Najdeš tu svůj profil v místnosti, místní název, správu přístupu, obnovení připojení a přeposílání dat.

| Záložka nastavení aplikace | Co v ní najdeš |
| --- | --- |
| Zvuk | Mikrofon, výstup, RNNoise, test hlasu, vyrovnání a rozmístění účastníků |
| Sdílení obrazovky | Rozlišení, FPS, datový tok, režim barev a přizpůsobení síti |
| Oznámení a pohyb | Náhledy zpráv, tóny, hlasitost upozornění a start po přihlášení |
| Klávesové zkratky | Globální klávesové zkratky a režim Push to Talk |
| Identita | Moje identita, důkazy, kontakty a zařízení |
| Zabezpečení | Bezpečnostní profil, Windows Hello a zamykání aplikace |
| Síť uzlů | Automatická detekce sítě, stav spojení, záložní cesta a provoz dobrovolného uzlu |
| Úložiště | Využití místa a správa příloh |
| Aktualizace | Ověření balíčku, vyhledání u členů a instalace |
| Vzhled chatu | Výchozí motiv, zvýraznění, pozadí a rozestupy zpráv |

Zvuk, kvalita videa, klávesové zkratky a volba Push to Talk se ukládají do `%LOCALAPPDATA%\OzvenaP2P\media.json` pod aktuálním účtem Windows. Po přetažení posuvníku se hodnota uloží při jeho uvolnění. Zapnutí mikrofonu, testovací nahrávka, konkrétní obrazovka, okno ani souhlas s přenosem zvuku aplikace se neobnovují. Změny místnosti potvrď přes **Uložit**. Provoz dobrovolného uzlu je po novém spuštění vypnutý.

### Klávesové zkratky

Otevři **Nastavení → Klávesové zkratky**. Klikni na kombinaci vedle akce a stiskni novou. Klávesa Esc úpravu zruší. Křížek vedle kombinace ji odebere. Tlačítko **Obnovit výchozí** vrátí všechny čtyři kombinace a vypne Push to Talk.

| Akce | Výchozí zkratka | Kdy funguje |
| --- | --- | --- |
| Ztlumit nebo zapnout mikrofon | Ctrl + Shift + M | V připojeném hovoru |
| Vypnout nebo zapnout poslech | Ctrl + Shift + D | V místnosti |
| Vybrat zdroj nebo ukončit sdílení | Ctrl + Shift + S | V místnosti |
| Push to Talk | F9 | V připojeném hovoru se zapnutým režimem |

Zkratky platí také v jiných aplikacích a při skrytém okně BitWave. Při odchodu z místnosti se uvolní. Pokud kolidují s programem nebo hrou, změň je nebo je odeber. Pro písmena, číslice a mezerník použij Ctrl nebo Alt, případně přidej Shift. Klávesy F1 až F11 a F13 až F24 můžeš přiřadit i samostatně. Obsazené kombinace aplikace ohlásí.

- **Push to Talk** je ve výchozím stavu vypnutý. Zaškrtni jej a připoj se k hovoru. Podrž F9 nebo svoji kombinaci a začni mluvit. Uvolnění vypne mikrofon. Ztlumení přes tlačítko mikrofonu nebo Ctrl + Shift + M zablokuje i nové stisky. Dalším přepnutím režim opět povolíš. Přepnutí režimu během hovoru vypne právě běžící mikrofon.
- Ikona reproduktoru nebo Ctrl + Shift + D vypne poslech hlasů, zvukového pozadí, zvuku sdílených aplikací a přehrávání testu, aniž by se změnila uložená hlasitost. Mikrofon i zvuky oznámení se ovládají samostatně.
- Ctrl + Shift + S otevře výběr monitoru nebo okna. Přenos začne po potvrzení **Spustit sdílení**. Při aktivním vysílání stejná zkratka přenos ukončí.

### Oznámení a pohyb

- Vypnutím **Ukázat odesílatele a text zprávy** nahradíš jméno i obsah nové zprávy obecným upozorněním v aplikaci i ve Windows. Obsah chatu v otevřeném okně zůstává viditelný. Příchody a odchody lze skrýt samostatně.
- Pokud vypneš zobrazování všech oznámení, počítadlo nepřečtených zpráv dál funguje. Zvuky se nastavují nezávisle. Tón při nové zprávě je ve výchozím stavu vypnutý. Když máš chat v popředí a sleduješ nejnovější zprávy, příchozí zpráva nepípne ani při zapnutém tónu.
- Posuvník **Hlasitost** mění všechny zvuky upozornění od 0 do 100 %. Tlačítka vedle přepínačů přehrají ukázky na výchozím výstupu Windows. Při 0 % jsou oznámení tichá. Hlasitost hovoru a sdílení se nemění.
- Nastavení se automaticky ukládá do `%LOCALAPPDATA%\OzvenaP2P\notifications.json`. Soubor obsahuje volby oznámení, výchozího zvukového pozadí a omezení pohybu. Při poškození souboru se náhledy zpráv z bezpečnostních důvodů vypnou.
- **Spustit BitWave po přihlášení do Windows** je volitelné. Po zapnutí vznikne pod aktuálním účtem položka `BitWave` v `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. Při aktualizaci na stejném místě může zůstat původní název položky WaveRoom kvůli nastavení Windows. Po přihlášení se objeví pouze ikona u hodin. Na pozadí se obnoví všechna připojení z předchozího spuštění, pro která je obnova povolená. Mikrofon zůstane vypnutý. Okno otevřeš kliknutím na ikonu nebo běžným spuštěním aplikace. Pokud Windows spouštění blokují, zkontroluj také **Nastavení → Aplikace → Po spuštění**.
- Při přesunu přenosné verze nejprve automatické spouštění vypni a po přesunu ho znovu zapni. Odinstalátor Velopacku odstraní položku, pokud patří odinstalovávané kopii.

## Připojení

1. Vyber **Vytvořit**, zadej přezdívku a případně název místnosti. Klikni na **Vytvořit místnost**.
2. Klikni na **Kopírovat pozvánku** a celý kód pošli soukromě ostatním.
3. Na druhém počítači zvol **Pozvánka**, vyplň jiné jméno a vlož pozvánku. Pro `bw2-` potřebuješ heslo a BitWave 0.54.0 nebo novější. Pro `bw1-` potřebuješ heslo a BitWave 0.53.0 nebo novější. U běžné pozvánky `oz5-` potřebují účastníci BitWave 0.40.0 nebo novější. Každé spojení musí podporovat X25519MLKEM768. Pozvánky `oz5-` zůstávají stejné. Starou pozvánku `oz4-` lze dál otevřít ručně přes původní síť iroh, která může využít veřejný relay. Pro přechod na DHT založ novou místnost a jednou rozešli novou pozvánku.
4. Enter odešle zprávu. **Připojit se k hovoru** zapne poslech. Mikrofon se zapíná samostatně. Zvuk nastavíš přes **Nastavení → Zvuk** i přímo u ovládání hovoru.

## Zvuk hovoru

Volby se projeví během hovoru a zůstanou uložené i po restartu. Zařízení se obnovují podle identifikátoru Windows, takže se nezamění dva stejně pojmenované mikrofony. Pokud zařízení chybí, připoj ho a obnov seznam nebo výslovně vyber náhradní zařízení. Otevření nastavení mikrofon nezapíná. Při zapnutém mikrofonu ukazuje lišta jeho úroveň po zpracování.

### Zařízení a hlasitost

- V seznamech **Mikrofon** a **Výstupní zařízení** vyber konkrétní zařízení nebo výchozí zařízení Windows. Výchozí volba se vyhodnotí při otevření zvukového proudu. Po připojení sluchátek zvol **Obnovit zařízení** a vyber je v seznamu. Pokud se vybraný mikrofon odpojí, BitWave sama nepřejde na jiný.
- **Citlivost** upravuje hlasitost mikrofonu v rozsahu 0–200 % po potlačení ozvěny a ruchu a před omezením špiček. Základ je 100 %. Při zesílení můžeš zvýraznit šum. Pro vypnutí snímání v hovoru použij **Ztlumit**.
- **Hlasitost** řídí poslech ostatních účastníků, testovací nahrávky i zvuku sdíleného okna v rozsahu 0–100 %. Nastavení neovlivní hlasitost Windows ani zvuk vysílaný ze sdíleného okna.

### Hlasy účastníků

V **Nastavení → Zvuk → Hlasy účastníků** ovládáš vlastní poslech. Pokud je hovor v jiné otevřené místnosti, vidíš účastníky z ní. Změny neovlivní poslech ostatních ani zvuk sdíleného okna.

- **Automaticky vyrovnávat hlasitost** je ve výchozím stavu zapnuté. Každý hlas se vyrovnává zvlášť. Při pauzách se zesílení nezvyšuje.
- Posuvník u jména upravuje hlasitost po vyrovnání od 0 do 200 %. Při 0 % daného člověka neuslyšíš. **Obnovit** vrátí jeho hlasitost na 100 % a polohu doprostřed k tobě.
- Zapni **Prostorový zvuk**, vyber jméno a kliknutím nebo tažením v ploše nastav polohu. Vlevo a vpravo se mění poměr stereo kanálů, dál od tebe hlas slábne. Na mono zařízení se uplatní jen vzdálenost. Jde o stereofonní rozmístění bez simulace HRTF.
- BitWave si pamatuje změny podle otisku ověřené identity. Změna přezdívky, místnosti ani restart je nezruší. V souboru `media.json` na tomto počítači zůstane pro každého upraveného účastníka otisk a nastavení. Otisk není šifrovaný. Při volbě **Tuto návštěvu neukládat** zůstanou individuální změny jen po dobu návštěvy. Oba hlavní přepínače platí pro celou aplikaci.

### Jak se slyšet

Vyber vstup a výstup a klikni na **Spustit test · 5 s**. Mluv přirozeně. Po pěti sekundách se mikrofon vypne a uslyšíš svůj hlas po stejném zpracování jako v hovoru. Zkouška nezahrnuje výpadky sítě ani zvuková zařízení příjemce. Pokud jsi v hovoru mluvil, test tě ztlumí. Po zavření nastavení opět zvol **Zapnout mikrofon**, až budeš chtít mluvit s ostatními.

Testovací zvuk zůstává v paměti počítače a neposílá se členům místnosti. **Přehrát znovu** zopakuje poslední záznam. Po změně filtrů nebo citlivosti použij **Nahrát znovu**. Opuštěním záložky Zvuk, zastavením testu nebo novým nahráním předchozí záznam zahodíš.

Při zapnutém mikrofonu nebo testu BitWave vyhodnocuje signál před filtrací. Pokud upozorní na přebuzení vstupu, sniž hlasitost mikrofonu ve Windows nebo se trochu vzdal. Při nadměrném zesílení v aplikaci sniž **Citlivost**. Při velmi slabém signálu, delším digitálním tichu nebo neplatných vzorcích zkontroluj vybrané zařízení. Samotné ticho může způsobit i hardwarové ztlumení. V hovoru se kliknutím na upozornění dostaneš do nastavení zvuku.

### Filtry hlasu

- **Potlačit ozvěnu** používá jako referenci hlasy přehrávané aplikací BitWave a zvuk sdíleného okna, který posloucháš v aplikaci. Filtr se přizpůsobuje místnosti. Po zapnutí nebo přesunutí reproduktorů mu nech několik sekund. Pokud slyšíš vlastní hlas zpátky, měl by mít tuto volbu zapnutou především účastník, u kterého reproduktory hrají do mikrofonu.
- **Potlačení ruchu** začíná na středním stupni. Pro čistou řeč se sluchátky vyzkoušej mírné potlačení. Silné potlačení pomáhá u stálého hluku, může však změnit barvu hlasu. Cizí řeč a náhlé údery nemusí zcela odstranit.
- **AI · RNNoise** v části **Potlačení ruchu** spustí místní filtr přes knihovnu `nnnoiseless`. Filtr zpracuje dvě 10ms části při 48 kHz. Přenos hlasu zůstává na 16 kHz. K filtraci nepotřebuješ internet. Můžeš ji vyzkoušet v testu mikrofonu. Licenci najdeš v balíčku v souboru `media/nnnoiseless-COPYING.txt`.
- **Omezit hlasité špičky a lupnutí** zmírňuje jednotlivé impulzy a drží špičky mikrofonu přibližně pod −1,4 dBFS. Pokud zvuk zkresluje už při snímání, sniž vstupní citlivost ve Windows. Při souběhu několika hlasů se jejich součet omezuje i na výstupu.
- Mikrofon používá 20ms pakety mono PCM 16 kHz. Převod vzorkovací frekvence zařízení probíhá přes SpeexDSP. Přehrávač má pro každý hlas vlastní vyrovnávací paměť s počáteční zásobou 40 ms a po výpadcích až 80 ms. Krátkou mezeru překlene útlumem konce předchozího paketu. Delší výpadek může být slyšet. Pro řazení paketů a rozpoznání duplicit aktualizuj obě strany na verzi 0.12.0. Starší odesílatelé používají pořadí příjmu.
- Zpracování probíhá místně. Filtr mikrofonu nemění přenášenou stereo stopu sdílené aplikace. Zvuk jiných programů přehrávaných mimo BitWave není součástí reference. Při hlasitých reproduktorech nebo dlouhé prodlevě bezdrátového zařízení mohou pomoci sluchátka.

Zdrojové soubory použité části [SpeexDSP 1.2.1](https://downloads.xiph.org/releases/speex/speexdsp-1.2.1.tar.gz) jsou ve složce vendor/speexdsp. Cargo je překládá pomocí build.rs a staticky připojuje k aplikaci. Licenční podmínky najdeš v souboru media/SpeexDSP-LICENSE.txt v distribučním balíčku a ve vendor/speexdsp/COPYING ve zdrojích. Testy zvuku lze spustit příkazem `cargo test --release --locked audio:: -- --nocapture`. Používají syntetické signály a nepotřebují mikrofon.

## Automatické vyhledávání

V úvodním okně vyber **Najít** a zadej svoje jméno. Po dobu otevření záložky BitWave hledá veřejné místnosti v LAN i DHT a ověřuje dostupnost uložených místností `oz5-` i přes internet. Při hledání nevstupuje do chatu ani do hovoru. Tlačítko **Obnovit** zahájí nové hledání.

### Vyhledání veřejné místnosti

**Najít** kombinuje uložené místnosti, nabídky ze stejné sítě a veřejný katalog přes DHT. Stejnou místnost zobrazí jednou a přednost má čerstvá nabídka z LAN. Seznam může obsahovat různé místnosti se stejným názvem. Pokud chceš mít jistotu, kterou místnost otevíráš, získej pozvánku od známého.

- **LAN** používá IPv4 multicast na 239.255.82.32:42539/UDP s dosahem jedné sítě. Podepsaná nabídka přichází každých 800 ms. Bez obnovení ji klient skryje přibližně za čtyři sekundy. Adresu pro přímé spojení získává z příchozího paketu.
- **DHT** zveřejňuje veřejný název, identifikátor místnosti, přístup k historii, obsazenost, časové pořadí a podpis dočasného koncového bodu. Údaje umožňují vstup a kdokoli si je může uložit. Klient ignoruje nabídky staré 75 sekund a více. Jeden z připojených členů se pokouší obnovit záznam přibližně každých 24 sekund. Změny obsazenosti nebo vydávajícího člena vyvolají dřívější pokus, sousední změny se mohou sloučit. Síťová operace může trvat déle.
- **Dělení katalogu** začíná osmi stránkami. Každá obsahuje nejvýše tři samostatně podepsané nabídky a příznaky dvou podřízených větví. Po zaplnění stránky určí další bit identifikátoru místnosti, kam nová nabídka patří. Původní záznamy zůstávají na své stránce. Struktura se obnovuje po 15 minutách s krátkým překryvem období. Při zápisu se kontroluje předchozí verze stránky. Souběžné zápisy, výpadky nebo přepsání sdílených stránek mohou nabídky dočasně skrýt. Neexistuje autoritativní seznam všech místností.
- **Gossip** přenáší oběma směry při ověřování přes QUIC až tři podepsané změny na výměnu. Prohlížeče nabídek a aktivní členové veřejných místností tak předávají zprávy o dalších veřejných místnostech. Přenáší se původní podpis a čas. Mezipaměť pro předávání má 128 položek, nezávisle na velikosti katalogu. Záznamy neobsahují IP adresy. Internetové kontakty se dohledávají zvlášť. Přímé měření i výměnu změn může omezit NAT nebo blokované UDP.
- **Živá kontrola** používá oddělený protokol QUIC. Klient pracuje nejvýše se čtyřmi souběžnými dotazy na viditelné položky. Po dokončení kontroly čeká přibližně šest sekund před dalším dotazem. V této době může protistrana stejnou cestou oznámit změnu nebo odchod. Číslo v ms je doba dotazu a odpovědi po navázání spojení. Po 15 sekundách výsledek přestává být čerstvý. Poslední nabídka ještě může být vidět do vypršení platnosti.
- **Důvěra** vychází z podpisu dočasného klíče konkrétního koncového bodu. Podpis chrání obsah nabídky při předávání. Vlastnictví názvu, úplnost seznamu ani pravdivost hlášeného počtu členů nezaručuje. Konečnou kapacitu kontroluje místnost při připojení. Čas na obou zařízeních musí být synchronizovaný.
- LAN a DHT vyžadují UDP. Při nedostupnosti katalogu lze použít pozvánku. Starší možnost žádostí o vstup v LAN s potvrzovacím kódem byla odstraněna.

### Návrat přes internet

Uložené místnosti zůstávají v profilu Windows, dokud je nezapomeneš. Název a pozvánku ukládá do `%LOCALAPPDATA%\OzvenaP2P\rooms.dpapi` pomocí Windows DPAPI. Historie začíná až návštěvami ve verzi 0.6.0. Místní název upravíš v **Nastavení místnosti**.

- **Otevřít** použije uloženou pozvánku. U trvalých místností oz5 můžeš začít psát i bez odpovědi jiného člena.
- **×** po potvrzení odstraní uloženou pozvánku a místní historii včetně obrázků. **Tuto návštěvu neukládat** zabrání přidání nebo aktualizaci záznamu. Dříve uloženou položku ponechá.
- Automatická kontrola probíhá po otevření záložky a přibližně každých 25 až 43 sekund. Seznam se kontroluje po skupinách nejvýše deseti položek. U každé kontrolované místnosti `oz5-` kontroluje první dvě pozice v DHT. Ruční připojení vyzkouší až deset běžných pozic a dvě pro NAT. Pozvánky `oz4-` se přes internet automaticky nekontrolují. Soukromé místnosti se ve veřejném katalogu nezobrazují.

### Vyhledávání přes DHT

Nové místnosti používají síť BitTorrent Mainline DHT a podepsané záznamy podle [BEP 44](https://www.bittorrent.org/beps/bep_0044.html). Každý člen se pokouší zveřejnit svůj šifrovaný kontakt, i u soukromé místnosti. Kontakt obsahuje identifikátor koncového bodu a jeho veřejné adresy. Klíče jsou odvozené z pozvánky. U veřejné místnosti může z údajů v katalogu klíče pro vyhledání kontaktů odvodit kdokoli. U soukromé místnosti se pozvánka ani název nezveřejňují. Do DHT se neposílá chat, zvuk ani obraz. Provozovatelé uzlů mohou vidět IP adresu tazatele, časy a opakované dotazy na stejné záznamy.

Kontakt se obnovuje přibližně po 100 sekundách a při změně adresy nebo pozice člena. BitWave odmítá záznamy starší pěti minut. Kopie v síti mohou zůstat déle. Měj na počítači správný čas. Po nalezení kontaktu si BitWave ověří živou odpověď člena přes přímé spojení QUIC. Zápis do DHT sám o sobě nezaručuje dosažitelnost. Stav zápisu zkontroluješ přes **Místnost**.

K prvnímu připojení do DHT musí být dosažitelný alespoň jeden známý uzel. Výchozí seznam veřejných uzlů Mainline můžeš nahradit proměnnou prostředí `OZVENA_DHT_BOOTSTRAP`. Zadej jednu nebo více IPv4 adres uzlů DHT s portem, oddělených čárkou. Pro vyhledání stejného záznamu musí účastníci používat stejnou síť DHT. Při výpadku DHT mohou stávající spojení i vyhledávání v LAN pokračovat.

### UDP hole punching bez přesměrování portů

U místností `oz5-` je funkce zapnutá automaticky. Vytvoř místnost nebo otevři stávající pozvánku. Počkej, až se v **Nastavení místnosti → Připojení a přeposílání dat** ukáže **kontakt v DHT**. Druhý účastník zvolí **Připojit**. Připojení může trvat několik desítek sekund. Při souběžném příchodu více lidí může být potřeba pokus zopakovat.

- **DHT · NAT · neověřeno** znamená, že je dostupný čerstvý šifrovaný kontakt, ale zatím nepřišla přímá odpověď. Výpis **Najít** neodesílá žádosti o zpětné spojení. **Online** se zobrazí až po ověření živého člena.
- BitWave zjišťuje veřejnou IPv4 a port pomocí [STUN](https://www.rfc-editor.org/rfc/rfc8489.html). Výchozí služba [Cloudflare STUN](https://developers.cloudflare.com/realtime/turn/) na `stun.cloudflare.com:3478` vidí zdrojovou adresu, port a časy dotazů. Nedostává pozvánku, zprávy, zvuk ani obraz. Pokud první služba neodpoví, výchozí seznam zkusí také Google STUN na `stun.l.google.com:19302`, který vidí stejné síťové údaje. Kontrola se opakuje přibližně po 15 sekundách. Při vytvoření nebo připojení k místnosti `oz5-` se spouští i v LAN.
- Po kliknutí na připojení se může do DHT uložit další šifrovaný kontakt s adresou pro zpětný pokus. Příjemce přijímá žádost starou nejvýše 25 sekund. Při ztrátě nebo souběhu se žádost může jednou zopakovat. Obě strany odešlou krátké UDP pakety a ověří spojení přes QUIC. Zjištění portu, otevření cesty a komunikace po této cestě používají stejný UDP socket.
- Stav v nastavení oznamuje dostupnost kontaktu v DHT. Skutečné spojení s ostatními zkontroluj podle počtu připojených členů. Pro každou dvojici se hledá samostatná cesta. Přímé spojení může fungovat i za CGNAT, pokud síť zachovává stejné mapování UDP portu vůči různým cílům. U [mapování podle cíle](https://www.rfc-editor.org/rfc/rfc5128.html#section-3.3) a při blokování UDP může pokus selhat.

Pokud chceš vlastní STUN, nastav před spuštěním proměnnou prostředí `OZVENA_STUN` ve tvaru `server:port`. Pro vypnutí použij `off`. BitWave pak dál používá běžné přímé spojení, IPv6 a LAN. V PowerShellu v adresáři s aplikací můžeš například spustit

```powershell
$env:OZVENA_STUN = 'off'
.\BitWave.exe
```

### Když se přes internet nepřipojíš

1. Ověř, že síť dovoluje UDP. Vyhledávání v Mainline používá IPv4. Pro vlastní přenos může posloužit i přímo dosažitelná veřejná IPv6.
2. Pokud automatické propojení selže, můžeš pro běžnou přímou cestu zvolit stálý místní port. Například v PowerShellu v adresáři s aplikací spusť následující příkazy.

```powershell
$env:OZVENA_UDP_PORT = '42540'
.\BitWave.exe
```

3. Na routeru přesměruj stejný UDP port na tento počítač a ve firewallu povol příslušný provoz BitWave. Pokud má veřejná strana jiný port nebo automaticky zjištěná adresa nesedí, nastav před spuštěním také `OZVENA_PUBLIC_ADDR` ve tvaru `veřejná_IP:port`. U IPv6 dej adresu do hranatých závorek. Tyto proměnné nastavují běžnou přímou cestu. UDP hole punching a DHT používají každý samostatný socket.
4. Vyzkoušej připojení z jiné sítě. Za CGNAT, symetrickým NAT nebo při blokování UDP může přímé spojení selhat. U místností se třemi a více členy může pomoci společný účastník. Pro spojení dvou lidí lze před vstupem povolit dobrovolné uzly mimo místnost.

### P2P relay přes člena místnosti

Když se dva členové místnosti `oz5-` nedokážou spojit přímo, může jejich provoz předávat další člen. Například Tomáš a Matěj jsou každý za přísným CGNAT, ale oba se spojili s Klárou. Pokud má Klára zapnuté přeposílání, spojí se přes ni. V seznamu členů Tomáš u Matěje uvidí **Relay · Klára**.

- BitWave nejdřív zkouší přímou cestu. Přibližně pět sekund po zjištění společného prostředníka začne u chybějícího spojení zkoušet i záložní cestu. Během spojení přes prostředníka se dále pravidelně pokouší o přímé spojení. Jakmile uspěje, upřednostní ho.
- Přeposílání je v nové relaci aplikace zapnuté. Otevři **Nastavení místnosti**, změň volbu **Přeposílat data ostatních členů při výpadku přímé cesty** a vyber **Uložit**. Změna platí do ukončení aplikace. I po vypnutí můžeš pro vlastní spojení využít ostatní.
- V nastavení uvidíš množství přeposlaných dat od vstupu do místnosti. Prostředník přijímá i odesílá data. Za sekundu přepošle dohromady nejvýše 6 MB datagramů, tedy 48 Mb/s před přičtením režie sítě. Limit se týká jen pomocného přeposílání. Na pomalé síti může trpět kvalita hovoru i obrazu.
- Koncová zařízení navazují vlastní šifrované spojení QUIC. Prostředník vidí, mezi kterými členy přeposílá data, jejich objem a časy. Z přeposílaných paketů nečte obsah. Jako člen společné místnosti samozřejmě dál dostává zprávy a média určené i jemu.
- Prostředník předává data pouze mezi členy, se kterými je přímo spojený. Přes další prostředníky se cesta neřetězí. Při jeho odchodu nebo vypnutí přeposílání BitWave vyhledá jiného společného člena. Přepnutí může krátce přerušit přenos.
- U dvoučlenné místnosti není třetí člen, který by mohl přeposílat provoz. Když přímá cesta nefunguje, lze využít následující volitelnou síť.

### Jak se členové dohodnou na uzlech přes DHT

- Veřejný uzel vystavuje oddělené nabídky pro skupiny a pro starší párování. Klient pro skupiny přijímá z DHT jen číselné veřejné IPv4 na TCP 42541. Po navázání TLS si před odesláním údajů místnosti vyžádá potvrzení podpory skupin. Výchozí seznam veřejných uzlů BitWave nemá.
- Po úspěšné registraci může člen sdílet adresy a dočasné veřejné klíče uzlů v podepsaném šifrovaném záznamu místnosti. Klienti upřednostňují tyto kontakty a kontrolují shodu klíčů. Záznam přijímají nejvýše 125 sekund. Kontakt může obnovit kterýkoli člen. Restart uzlu změní klíč a může vyžadovat vypršení staré nabídky.
- Aktivní přenos při výpadku DHT může pokračovat. Hledání dalších uzlů závisí na dostupnosti DHT a ochotných provozovatelích. Pokud se nepodaří registrovat skupinový uzel a klient nemá spojení s členem, může zkusit starší párování pro dva. V přehledu se označuje **DHT · dvojice**. Stav **Uzel v DHT · neověřeno** v nabídce **Najít** znamená čerstvou nabídku bez navázání živého spojení.
- Se zapnutým automatickým hledáním se klient může registrovat u více uzlů i při přímém spojení. Provozovatelé vidí síťové adresy, dočasné identifikátory a provozní metadata stejně jako u ručních uzlů. První výběr veřejného uzlu neověřuje důvěryhodnost provozovatele. Pozvánka se nezveřejňuje.

### Provoz dobrovolného uzlu

Pokud máš předem domluvenou adresu, stačí **Spustit TCP uzel bez zveřejnění v DHT**. Následující postup využij pro veřejné nabízení svého uzlu.

- Na samostatném počítači, který je dostupný z internetu přes veřejnou IPv4 a **TCP 42541**, otevři **Síť uzlů → Provoz vlastního TCP uzlu → Zveřejnit adresu a spustit uzel**. Za běžným routerem může provozovatel uzlu potřebovat přesměrování tohoto TCP portu a povolení ve firewallu. Aplikace sama pravidla firewallu nemění.
- Funkce zveřejní IP adresu a port uzlu v síti BitTorrent Mainline DHT přes [BEP 5](https://www.bittorrent.org/beps/bep_0005.html). Hláška **Oznámeno v DHT** potvrzuje zápis. Dosažitelnost z jiné sítě ověří až úspěšné připojení. Oznámení se při úspěchu obnovuje po osmi minutách.
- Panel ukazuje počet spojených dvojic a objem přeposlaných dat. Starší režim párování obslouží nejvýše dvě dvojice a osm čekajících rezervací. Skupinový režim propojuje až deset členů místnosti. Služba má celkem 24 míst pro klientské úlohy. Společný limit přeposílání je přibližně 32 Mb/s před přičtením režie sítě. Přenos zatěžuje příjem i odesílání a při ztrátách může mít vyšší zpoždění.
- Uzel může běžet i mimo místnost. Přes **Síť uzlů → Zastavit uzel** nebo ukončením aplikace se zastaví a ukončí aktivní cesty. Síť uzlů najdeš v nastavení aplikace vedle pozvánky. Starý záznam v DHT může ještě nějakou dobu zůstat viditelný.
- Obě strany navazují odchozí TCP spojení. Ve starším režimu přes DHT uzel spáruje dva přihlášené klienty podle jednorázové náhodné hodnoty. Neotevírá spojení na cílovou adresu zadanou klientem. Údaje pro spojení se ukládají do podepsaného šifrovaného záznamu místnosti, který aplikace přijímá nejvýše 125 sekund.
- Dobrovolný uzel vidí párovací údaje a obě IP adresy. Síť po cestě může vidět adresy, veřejný klíč uzlu, čas a objem provozu. Obě TCP spojení vyžadují TLS 1.3 s X25519MLKEM768 ještě před odesláním párovacího údaje. Ve starším režimu párování přes DHT si první klient zvolí veřejný uzel bez předchozí znalosti jeho identity. Druhý ověřuje klíč stejného uzlu podle šifrované nabídky v DHT. Při restartu uzlu se jeho klíč změní a je potřeba nová nabídka. Chat, hlas, obraz, zvuk a seznam členů cestují uvnitř dalšího spojení QUIC ověřeného mezi koncovými klienty. Uzel nedostane pozvánku ani klíč místnosti. Cizí uzel může provoz zdržet nebo zahodit. Služba nemá externí bezpečnostní audit.

## Místnost bez koordinátora

Každý účastník má vlastní spojení s každým dalším členem. V místnosti pro 10 lidí má každý 9 spojení a celkem existuje 45 dvojic. Počet svých spojení vidíš pod vlastním jménem. Počkej, až budou všichni propojeni. Zprávy, mikrofon a zvuk aplikace používají spojení mezi jednotlivými účastníky. Spojení může vést přímo, přes společného člena nebo přes dobrovolný uzel. Pokud některá dvojice není spojena, může se ztratit zpráva nebo zvuk mezi těmito dvěma členy.

Všichni mohou zkopírovat stejnou pozvánku. Každý člen nezávisle nabízí kontakty pro připojení k místnosti. Po odchodu zakladatele pokračují ostatní přes stávající spojení. Uloženou místnost oz5 můžeš znovu otevřít stejnou pozvánkou i po odchodu posledního člena. Uloženou historii můžeš dál číst přes ikonu hodin u místnosti. V chatu se starší položky načítají postupně. Jedna zpráva může mít až 2 000 znaků.

Při zahájení sdílení si aplikace automaticky vyžádá potvrzení od všech připojených členů. Každý přidělí nejvýše jeden souhlas. Při souběhu žádostí rozhodne pořadí identifikátorů. Změna účastníků může rozběhnutou žádost zrušit. V takovém případě spusť sdílení znovu po propojení všech členů. Při rozdělení sítě nelze zaručit jediného vysílajícího napříč oddělenými skupinami.

Spojení jsou šifrovaná přes QUIC. Pro přenos používá BitWave [iroh](https://docs.rs/iroh/1.7.0/iroh/). V místní síti hledá členy také pomocí UDP multicastu. Členové si navzájem předávají síťové adresy, takže mohou vidět tvou IP adresu. Pozvánka obsahuje přístupový klíč. Dávej ji jen lidem, kterým důvěřuješ.

### Jak se dělí zátěž

Vysílající zakóduje a podepíše každý snímek jednou. V propojené skupině se dvěma a více diváky jej pošle jednomu z nich. Tento divák předá stejná data ostatním bez dalšího kódování. Vysílající vybírá diváky podle množství již přidělených dat a měřené kvality jejich přenosu. Příjemci kontrolují podpis a pořadí snímků. Pokud žádný divák nemůže zastat přeposílání, vysílající odešle snímek každému zvlášť. Pomalá linka diváka může způsobit výpadky u dalších lidí.

Příklad pro 4 členy a 9 Mb/s videa při rovnoměrném rozdělení vychází na přibližně 9 Mb/s odesílaných vysílajícím a 6 Mb/s odesílaných každým ze tří diváků. Každý divák přijímá 9 Mb/s. Výpočet nezahrnuje zvuk ani síťovou režii. Zvuk okna přidává vysílajícímu asi 1,54 Mb/s na každého diváka.

## Obraz a zvuk

### Obraz v obraze

Když někdo sdílí obrazovku, klikni vedle **Celá obrazovka** na **Obraz v obraze**. V úzkém okně se zobrazí jen ikona malého obdélníku ve větším. Plovoucí okno můžeš posouvat a měnit jeho velikost. Zůstane nad ostatními okny i po minimalizaci BitWave a při změně místnosti. Dvojklikem nebo tlačítkem **Zpět do místnosti** se vrátíš k přenosu. Klávesou Esc v plovoucím okně ho zavřeš.

Plovoucí okno používá stejný dekódovaný obraz, pro HDR se zobrazí SDR náhled. Pro plný HDR výstup použij F11. Okno se zavře při skončení přenosu, zamknutí BitWave, skrytí do oznamovací oblasti nebo zahájení sdílení vlastního monitoru.

### Sdílení monitoru nebo okna

- Vyber **Sdílet obrazovku**. Na záložce **Monitory** nebo **Okna** klikni na miniaturu a zkontroluj větší náhled. Při výběru monitoru může být vidět i samotná BitWave. Na stránce jsou až tři zdroje, další najdeš přes **Další** a **Zpět**. Po otevření nového okna nebo připojení monitoru použij **Obnovit seznam**.
- Náhledy se obnovují rychlostí až 5 FPS pouze v paměti počítače. Obraz ani zvuk vybraného zdroje se ostatním neposílá, dokud nepotvrdíš **Spustit sdílení**. Mikrofon v hovoru funguje samostatně. Pouze jeden účastník může vysílat. Jeho odchod uvolní sdílení.
- U okna lze zaškrtnout **Sdílet také zvuk aplikace**. Přenos zahrnuje zvuk procesu a jeho potomků, tedy někdy také jiných karet nebo oken stejného programu. U celé plochy se zvuk systému nevysílá. Ostatní slyší přenos nezávisle na hovoru a mohou jej samostatně ztlumit.
- Zvuk okna používá [Windows WASAPI process loopback](https://learn.microsoft.com/en-us/samples/microsoft/windows-classic-samples/applicationloopbackaudio-sample/) od sestavení Windows 20348. Doporučený systém je Windows 11. Při chybě zkus sdílení bez zvuku. Aplikace se sama nepřepne na nahrávání všech zvuků.
- Minimalizovaná nebo chráněná okna mohou přestat dodávat obraz. Pro výběr jiného zdroje nejdřív ukonči přenos.
- Kvalitu nastav v **Nastavení → Sdílení obrazovky** nebo u náhledu přes **Kvalita videa**. Tlačítko **Zpět k výběru** tě vrátí ke zdrojům. Během sdílení můžeš nad chatem otevřít **Kvalita videa** a potvrdit **Použít změny**. Přenos se krátce překreslí. Zdroj obrazu a zvuk zůstanou připojené. Potvrzená kvalita se obnoví i po restartu. Menší okno omezí skutečné rozlišení, aniž by přepsalo uloženou výšku. Při výběru bez aktivního zdroje se rozsah řídí nejvyšším připojeným monitorem.

### Nastavení kvality

| Volba | Možnosti | Výchozí |
|---|---|---|
| Rozlišení | Posuvník od 1080p do nativní výšky zdroje, po 2 px | 1920 × 1080 |
| Frekvence | 15, 24, 30, 45, 60 FPS | 60 FPS |
| Datový tok videa | 0,5 až 100 Mb/s po 0,5 Mb/s | 8 Mb/s |

Posuvník vychází z aktuální velikosti snímku vybraného monitoru nebo okna. U zdroje s výškou 1080 px je poloha pevná. Menší okno před sdílením zvětši. Při zmenšení pod 1080 px během přenosu se sdílení ukončí. Šířku aplikace spočítá podle poměru stran. Kvůli formátu 4:2:0 zaokrouhluje nativní liché rozměry dolů na sudé. Na širokoúhlém monitoru 3440 × 1440 tedy můžeš přenášet od 2580 × 1080 po 3440 × 1440. Vnitřní zarovnání enkodéru příjemce ořízne. Limit rozměru je 8192 px na každé straně a nejvýše 8192 × 4320 pixelů celkem. Ovladač může mít nižší limit.

Pro 1440p při 60 FPS zkus 22 Mb/s, pro 4K při 60 FPS 45 Mb/s. Posuvníky jsou nezávislé. Uprav je i během vysílání přes **Kvalita videa**. Číslo FPS označuje cíl pro pohyblivý obsah. Skutečná frekvence závisí na zdroji, grafice a síti.

V části **Barvy** vyber režim pro celou místnost. Můžeš jej změnit také během sdílení.

- **SDR 8 bitů** je výchozí režim pro běžný obsah.
- **SDR 10 bitů** používá desetibitové video BT.709. Běžné okno přehrávače zobrazuje osmibitový náhled.
- **HDR 10 bitů** přenáší jas podle ST 2084 (PQ) a barvy BT.2020. Pro skutečný HDR zdroj zapni HDR v nastavení obrazovky Windows a používej HDR obsah. Převedením běžné plochy do PQ nevzniknou nové detaily ve světlech. Při sledování přesuň BitWave na monitor s aktivním HDR a stiskni F11. Přehrávač použije samostatné okno s výstupem scRGB. Zavři jej klávesou Esc, F11 nebo dvojklikem. V chatu, náhledech a při vypnutém HDR se jas přizpůsobí SDR. Po změně režimu monitoru otevři celou obrazovku znovu.

Při spuštění, změně rozměrů, FPS, barev nebo příchodu a odchodu diváka si klienti od verze 0.18.0 ověří společné nastavení. Každý počítač se svého ovladače zeptá na podporované frekvence pro navržené rozměry a formát NV12 nebo P010. Odesílatel ověří i nástroje AV1 potřebné pro vlastní enkodér. Aplikace zkouší zvolenou výšku a nižší stupně 2160p, 1440p a 1080p podle poměru stran zdroje. U každé výšky upřednostní vybrané barvy a nejvyšší společné FPS do zadaného limitu. Při chybějící podpoře 10 bitů zkusí SDR 8 bitů. HDR lze přijímat i na SDR monitoru díky převodu jasu. V záhlaví vidíš dohodnutý režim, původní volby zůstanou v nastavení.

Klientům s AV1 bez nového vyjednávání a při chybějící odpovědi po dvou sekundách BitWave přiřadí nejvýše 1080p SDR 8 bitů při 30 FPS. Členové bez hardwarového dekodéru AV1 mohou dál psát a mluvit, obraz neuvidí. Pokud se nenajde společný režim pro diváky s AV1, sdílení se nespustí. Podpora hlášená ovladačem nezaručuje stejný výkon za každé zátěže.

HLG, dynamická HDR metadata a přenos metadat masteringového monitoru aplikace nepodporuje.

- **Přizpůsobit datový tok síti** je ve výchozím stavu zapnuté. Při ztrátách paketů, růstu odezvy nebo zahlcení front se datový tok společného přenosu sníží. Po několika stabilních měřeních opět roste. Při přenosu přes dobrovolný uzel je automatický strop 24 Mb/s dělený počtem spojení přes tyto uzly. Ruční režim míří na nastavenou hodnotu. Změna cíle může způsobit krátkou prodlevu při obnovení enkodéru.
- **Živý náhled** ukazuje lokální obraz před kompresí v rozlišení do 640 × 360 při nejvýše 10 FPS. Vypneš ho tlačítkem **Skrýt náhled**. Pokud snímáš stejný monitor, na kterém máš otevřenou BitWave, může se obraz opakovat uvnitř sebe. Náhled skryj nebo sdílej jen okno.
- **Celá obrazovka** otevře video příjemci v samostatném okně. Funguje i dvojklik na obraz nebo F11. Okno zavřeš přes Esc, F11, dvojklik nebo v SDR tlačítkem při horním okraji.
- Pod ovládáním videa se přibližně po sekundě obnovuje skutečné rozlišení, počet snímků za sekundu a datový tok komprimovaného videa bez zvuku a síťové režie. **Výstup** měří snímky předané do odesílací fronty. **Příjem** měří dekódované snímky. Frekvence displeje může být jiná. **RTT** je doba tam a zpět po síti. **Ztráty** jsou podíl ztracených odchozích paketů QUIC v měřicím intervalu. U více spojení se u každého ukazatele zobrazuje nejvyšší hodnota. Po najetí myší uvidíš i vynechané snímky a aktuální cíl nebo dekodér.
### Cesta obrazu v aplikaci BitWave 0.40.0

Pro sdílení potřebuješ Windows 11 24H2 (sestavení 26100) nebo novější. Používej stejnou verzi BitWave na všech zařízeních. Vysílající potřebuje ovladač s hardwarovým kódováním AV1 přes Direct3D 12 a příjemce hardwarové dekódování AV1 přes Direct3D 12. Požadovaná kombinace rozlišení, profilu a funkcí kodeku musí být podporovaná ovladačem. Aplikace se při chybě nepřepíná na jiný kodek ani softwarové dekódování. Složku media vždy kopíruj spolu s EXE.

1. [Windows Graphics Capture](https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture) předává snímky vybraného monitoru nebo okna jako textury D3D11 ve formátu RGBA16F. Pouze na vstupu je D3D11 kopíruje na stejném GPU do sdílené textury. D3D12 otevře její handle a počká na signál synchronizačního objektu. Vrstva D3D11On12 se nepoužívá.
2. Výpočetní shader Direct3D 12 zachová poměr stran, použije plošný filtr a převede lineární scRGB na NV12 pro osm bitů nebo P010 pro deset bitů. Pro HDR používá převod primárních barev do BT.2020, přenosovou funkci PQ a omezený rozsah 4:2:0. Náhledy vznikají také na GPU.
3. Vlastní enkodér používá [D3D12 Video Encode pro AV1](https://microsoft.github.io/DirectX-Specs/d3d/D3D12_Video_Encoding_AV1.html). Získá možnosti ovladače, vytvoří enkodér a jeho paměť a předává textury NV12 nebo P010 do EncodeFrame. CPU čte komprimovaná data a metadata, ze kterých sestaví hlavičky AV1 a zprávy pro přenos mezi účastníky. Datový tok je cílová hodnota. Aplikace upravuje kvantizaci podle velikosti snímků na hranicích skupin snímků.
4. Vlastní parser v [media/parser.h](media/parser.h) přečte hlavičky OBU podle [specifikace AV1](https://aomediacodec.github.io/av1-spec/av1-spec.pdf), rozměry, nastavení filtrů, kvantizaci, reference a hranice dlaždic. [Dekodér](media/decode.h) ověří podporu konkrétního rozlišení, připraví parametry DXVA a předá komprimované dlaždice do [Direct3D 12 Video Decode](https://learn.microsoft.com/en-us/windows/win32/medfound/direct3d-12-video-overview) přes DecodeFrame na frontě VIDEO_DECODE. Po dokončení zkontroluje stav operace. Obraz i referenční snímky zůstávají v paměti GPU.
5. Po dokončení dekódování shader převede NV12 nebo P010 do RGBA pro egui. Pro HDR současně vytvoří lineární texturu RGBA16F. [Samostatné okno](media/hdr.h) předává tento obraz přes [DXGI ve formátu scRGB](https://learn.microsoft.com/en-us/windows/win32/direct3darticles/high-dynamic-range) přímo z GPU. Po síti jde pouze komprimované video. Zvuk aplikace se přenáší samostatně jako stereo PCM 48 kHz, mikrofon jako mono PCM 16 kHz.

Příjem podporuje proud BitWave s profilem AV1 Main, 8 nebo 10 bitů, 4:2:0, BT.709 nebo BT.2020/PQ v omezeném rozsahu, s klíčovými a navazujícími snímky s jednou referencí. Každý paket obsahuje jednu časovou jednotku s jedním OBU snímku. Klíčové snímky obsahují i hlavičku sekvence. Při výpadku číslování kodeku, chybě dekódování nebo přeplnění přijímací fronty vyšle příjemce požadavek na nový klíčový snímek. U rámců přicházejících různými cestami nejprve nechá alespoň 45 ms na srovnání pořadí. Požadavky se slučují s odstupem 250 ms a platí jen pro aktuální vysílání. Periodické klíčové snímky přibližně po sekundě zůstávají zálohou. Libovolné soubory AV1 a vícevrstvé proudy aplikace nepřehraje.

### Paměť GPU v klidu

Od verze 0.19.1 používá rozhraní egui menší bloky grafické paměti. Video dál používá vlastní prostředky DirectX 12. Po ukončení vysílání, změně zdroje přenosu nebo odchodu vysílajícího se na straně příjemce zahodí čekající snímky a uvolní se poslední obraz i dekodér. GPU dokončí již zadanou práci před uvolněním příslušných prostředků. Pozastavený obraz během aktivního sdílení zůstane viditelný.

Při porovnávání verzí ve Správci úloh Windows sleduj vyhrazenou paměť GPU procesu BitWave.exe. Použij stejnou velikost okna, měřítko obrazovky a stejný stav místnosti. Po ukončení příjmu zavři také případnou nabídku s živými náhledy a nech měření několik sekund ustálit.

### Asynchronní přenos

Při běžném sdílení neblokuje BitWave CPU čekáním na dokončení příkazu GPU. Fronty COMPUTE, VIDEO_ENCODE, COPY, VIDEO_DECODE a DIRECT si předávají závislosti přes [synchronizační objekty D3D12](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12commandqueue-wait). Dokončení kopie výstupu nebo převodu obrazu ohlásí [událost](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12fence-seteventoncompletion). Pracovní vlákno se probudí také při příchodu nového obrazu, síťových dat nebo při dosažení času dalšího snímku. Bez práce spí. Přenos AV1 i kontrola stavu dekódování používají trvale mapované buffery. CPU čte výsledek až po dokončení práce GPU. Při ukončení přenosu se prostředky uvolní po posledním použití na GPU.

Enkodér a dekodér začínají se třemi místy ve frontě. Po překročení dvojnásobku časového rozpočtu klesne limit na dvě místa. Po 60 rychlých snímcích se zvýší o jedno až na čtyři. Při 60 FPS činí rozpočet 16,67 ms. Příjemce používá tento rozpočet i u pomalejšího zdroje. Časovač po zpoždění omezuje dohánění zameškaných snímků. Před kódováním má přednost poslední dostupný snímek. Dekodér zachovává pořadí referencí AV1. V režimu HDR přeskočí aplikace pokus o prezentaci, pokud by plná fronta DXGI zablokovala vlákno.

Po najetí na statistiky videa uvidíš čas převodu a kopírování na GPU v mikrosekundách. Hodnoty ukazují poslední dokončený vzorek pro danou fázi v procesu. Nula může znamenat chybějící vzorek nebo nepodporované časové značky na kopírovací frontě. Doba zpracování v milisekundách zahrnuje čas od předání do kodeku po převzetí výsledku v aplikaci včetně front. Doba přenosu po síti se měří zvlášť. Údaj o obsazení počítá případy nedostupnosti prostředků GPU nebo prezentace od startu aplikace.

Velikost pracovních bufferů se řídí rozlišením, barevnou hloubkou a objemem dat. Síťová zpráva s videem má nadále strop 2 500 000 bajtů před obálkou distribuce. Pokud se snímek nevejde, aplikace zvýší kvantizaci a zkusí odeslat tentýž obraz jako nový klíčový snímek. Po dosažení limitu kvantizace vynechá příliš velký snímek a pokračuje klíčovým snímkem. Kvalita a frekvence mohou při velmi složitém obrazu přechodně klesnout.

Mezi texturami uvnitř GPU se data kopírují. Běžný přenos, zobrazení a náhledy nečtou celé nekomprimované snímky do operační paměti. Testy barev načtou jednotlivé kontrolní pixely. Metrika příjmu počítá dekódované snímky, frekvence vykreslení na displeji se může lišit.

## Aktualizace bez vlastního serveru

1. Vydavatel připraví nový podepsaný balíček `BitWave.bwupdate`. Kterýkoli člen přetáhne soubor do okna aplikace. Ověřený balíček se uloží jako `%LOCALAPPDATA%\OzvenaP2P\BitWave.bwupdate` a je dostupný ostatním. Pokud tam nový soubor chybí, BitWave zkusí dříve uložený `Ozvena.ozupdate`. Funguje i balíček vedle EXE, pokud není v mezipaměti jiný.
2. Připojený člen zvolí **Nastavení → Aktualizace → Vyhledat aktualizaci u členů**. Aplikace porovná nabídky všech připojených členů a zkusí nejprve nejvyšší verzi. Po stažení ověří podpis ECDSA P-256 a shodu verze. Když přenos selže, zkusí další nabídku.
3. Jen u novější verze se zobrazí **Nainstalovat a restartovat**. Potvrzením se ukončí spojení. Aktualizaci provede [Velopack](https://docs.velopack.io/getting-started/rust). Doporučuji předem dokončit hovor. K aktualizacím používej instalovanou verzi.
4. P2P aktualizace podporují verze od 0.2.0. Starou kopii 0.1.0 musíš jednou nahradit pomocí instalátoru. P2P podpis balíčku je oddělený od podpisu Windows Authenticode. Instalátor nemá podpis [Microsoft Authenticode](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/authenticode). Tento podpis umožňuje Windows ověřit vydavatele a zjistit, zda se podepsaný soubor změnil. U obou přípon ověřuje BitWave podpis stejným veřejným klíčem vydavatele.

## Sestavení pro vývojáře

Potřebuješ Rust MSVC x64, Visual Studio Build Tools s C++ a Windows SDK 10.0.26100 nebo novější, PowerShell 7.2+, .NET SDK a vpk 1.2.161.

```powershell
cargo build --release --locked
./media/Build-Media.ps1 -Destination target/release/media -TestParser
cargo test --release --locked
cargo test --release --locked hardware_ -- --ignored --nocapture
./tools/Video-Fixture.ps1 -Uhd
./tools/Video-Fixture.ps1 -Hdr
cargo test --release --locked discovery_private -- --ignored --nocapture
cargo test --release --locked public_stun_only -- --ignored --nocapture
cargo test --release --locked public_bootstrap_only -- --ignored --nocapture
cargo test --release --locked saved_over_relay_only -- --ignored --nocapture
cargo clippy --release --locked --all-targets -- -D warnings
```

Test `configured_tcp_no_udp_or_dht` spouští dvě instance bez UDP socketů a uzel bez zveřejnění na lokální smyčce. Ověřuje zprávu, hlas, obraz a zvuk aplikace. Test `configured_tcp_after_direct_timeout` ponechá dostupné UDP sockety, potlačí nalezení přímé cesty a ověří přechod na TCP po pěti sekundách. Test `configured_tcp_recovers_after_disconnect` přeruší spojení a ověří doručení další zprávy po novém spárování.

Běžná sada testuje zápis a vyhledání kontaktu v izolované DHT s deseti uzly a přímou odpověď přes QUIC. Test `volunteer_dht_two_clients_no_direct_link` spouští dobrovolný uzel na místní smyčce, dvanáct izolovaných uzlů DHT a dva klienty bez přímého spojení. Test `relay_blocked_pair_failover_and_recovery` vynutí výpadek jedné přímé cesty mezi místními klienty a ověří přenos dat, změnu prostředníka a návrat na přímou cestu. `relay_requires_a_willing_common_member` ověřuje chování při vypnutí přeposílání. Test `restricted_nat_dht_to_quic` simuluje dvě brány s překladem portů a filtrováním příchozích paketů podle adresy i portu protistrany. Kontroluje odpověď STUN, nefunkční běžnou trasu, domluvu přes DHT a výměnu zprávy přes QUIC. Test `public_stun_only` ověří veřejnou službu STUN. Test `public_bootstrap_only` ověří přístup k veřejným uzlům bez zápisu místnosti. Test `saved_over_relay_only` kontroluje původní síť pro starší pozvánky.

Test hardware_av1_async_ring zaplní obě fronty čtyřmi snímky 4K HDR, ověří pořadí výstupu a ukončí přenos s nedokončenými úlohami. Test hardware_av1_large_keyframe_retry ověřuje opakované kódování šumu ve 4K. Test hardware_av1_repair_over_mesh úmyslně vynechá snímek mezi dvěma klienty a ověřuje obnovení obrazu.

Testy přenosu videa včetně síťových testů potřebují kompatibilní grafiku a sestavený modul. Základní testy nesnímají plochu ani mikrofon. Integrační test živého okna ověřuje PID vlastního animovaného okna. S parametrem -Uhd po zahřátí měří 30 sekund 3840 × 2160 a následně přepne na 2560 × 1440. Bez parametru ověřuje i zvuk aplikace a náhledy v režimu 1080p.

Příkaz `./tools/Video-Fixture.ps1 -Hdr -Strict60` používá v testovacím okně vlastní přesný časovač, aby animace dodávala dostatek změn. Časování aplikace je stejné v obou režimech. Po zahřátí test vyžaduje za 30 sekund alespoň 1 799 nových snímků na vstupu enkodéru a stejný minimální počet při předání rozhraní příjemce. V každé sekundě musí být alespoň 59 snímků. Mezi snímky povoluje nejvýše 25 ms a pro 99 % rozestupů nejvýše 20 ms. Opakování obrazu v pohybující se scéně test odmítne. Pro diagnostiku bez těchto výkonnostních podmínek použij `./tools/Video-Fixture.ps1 -Hdr`. Ve výsledcích označuje `WGC` vstupy od Windows, `fresh` nové snímky přijaté enkodérem a `published` předání dekódovaného obrazu rozhraní. Skutečnou obnovovací frekvenci monitoru tento test neměří.

## Nové vydání

Zvyš verzi v Cargo.toml, aktualizuj Cargo.lock, sestav aplikaci a modul, pak spusť následující příkazy z kořene projektu. Zadej skutečnou cestu k soukromému klíči vydavatele. Nástroj čte klíč chráněný Windows DPAPI pod původním uživatelským účtem. Nikdy jej nepřidávej do zdrojového archivu ani nedávej hostům.

```powershell
dotnet tool install vpk --version 1.2.161 --tool-path .tools --allow-roll-forward
./tools/Publish.ps1 -PrivateKey C:\private\ozvena-publisher.dpapi -Target ./target -Releases ./Releases -Vpk ./.tools/vpk.exe
```

Ve složce Releases vznikne instalátor, aktualizační kanál Velopacku a podepsaný soubor `BitWave.bwupdate`. Skript vytvoří také kopii `BitWave.ozupdate` pro starší klienty. Interní identifikátor Velopacku `Ozvena` zůstává kvůli existujícím instalacím.

Pro místní kontrolu vydání použij vlastní testovací program ze stejného sestavení. Příklad předpokládá vydání v samostatných složkách. Místo `<hash>` doplň hodnotu z cesty vypsané prvním příkazem.

```powershell
cargo test --release --locked --no-run
./tools/Verify-Release.ps1 -Release ./Releases/0.65.0 -Previous ./Releases/0.64.0 -TestBinary './target/release/deps/bitwave-<hash>.exe'
```

Skript ověří podpis a přípravu aktualizace v dočasné instalaci, shodu balíčku Velopack s podepsanou aktualizací, obsah přenosného ZIPu i shodu hlavního programu a modulu médií s místním sestavením. Následuje zkouška přenosu aktualizace mezi místními klienty a ověření obnovy zálohy pod čistým profilem. Protokoly a pracovní kopie zůstanou v samostatné podsložce `target`. Skript nevyžaduje soukromý klíč vydavatele.

Ve zdrojích je pouze ověřovací klíč src/publisher.bin. Skript Initialize-Publisher.ps1 slouží výhradně k založení nové identity před úplně prvním vydáním nové větve produktu. Změna klíče přeruší důvěru existujících instalací. Uschovej původní klíč i přístup k původnímu profilu Windows.
