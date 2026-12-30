> **Archiv pracovní kopie před reorganizací.** Zahrnuje i změny po verzi 0.97.0. Aktuální návody najdeš v [rozcestníku](../README.md).

# BitWave 0.97.0

Aplikace pro Windows 11 24H2 (sestavení 26100) nebo novější, x64, v Rustu a egui. Vlastník nastaví kapacitu místnosti pro 2 až 128 členů. Účastníci mohou psát do společného chatu, mluvit a sledovat jeden sdílený zdroj obrazu. Novou instalaci spustíš souborem BitWave-win-Setup.exe.

## První připojení

1. Na úvodní stránce vyber **Mám pozvánku**, vlož celý kód, vyplň přezdívku a zvol **Připojit se**. Pokud místnost zakládáš, zvol **Vytvořit místnost** a po vytvoření pošli ostatním pozvánku soukromě.
2. Zprávu nebo připravenou přílohu odešleš ve výchozím nastavení klávesou **Enter**. Pro nový řádek ve zprávě i v popisku souboru použij **Ctrl+Enter**.
3. Kliknutím na telefon v záhlaví se připojíš k poslechu. Mikrofon zapni, až budeš chtít mluvit. Pro první sdílení obrazovky můžeš ponechat profil **Auto**.

| Co chceš udělat | Kam se podívat |
|---|---|
| Připojit se nebo upravit místnost | [Připojení](#připojení) · [Rozložení místnosti](#rozložení-místnosti) · [Osobní nastavení](#osobní-nastavení-místností) |
| Zavolat nebo změnit sluchátka | [Soukromé hovory](#přátelé-a-soukromé-hovory) · [Zvuková zařízení](../../docs/audio-devices.md) |
| Sdílet obraz nebo soubory | [Nahrávání](#živé-sdílení-a-povolení-nahrávání) · [Kvalita videa](#nastavení-kvality) · [Posílání souborů](#posílání-souborů) |
| Aktualizovat nebo sestavit aplikaci | [Aktualizace](#bitwave-update-engine) · [Sestavení a testy](#sestavení-pro-vývojáře) |

### Rychlé ovládání hovoru a sdílení

U mikrofonu a poslechu uvidíš typ připojení a dostupné údaje o baterii. Když ovladač zamění sluchátka a reproduktory, uprav **Ikonu výstupu** v nastavení zvuku. [Podporovaná zařízení a omezení detekce](../../docs/audio-devices.md)

Při odpojení sluchátek během hovoru BitWave pozastaví poslech a ztlumí mikrofon. Po návratu stejných sluchátek obnoví předchozí stav poslechu. Mikrofon zapneš ručně. Pokud chceš přepínat i na nově připojená sluchátka, v **Nastavení → Zvuk → Hovor** zapni **Automaticky přepínat na sluchátka**.

- Telefon v záhlaví místnosti tě připojí k hovoru s vypnutým mikrofonem. Pokud už voláš jinde, vrátí tě k probíhajícímu hovoru.
- Ikona zvukové vlny v záhlaví otevře **Můj poslech**. Uprav hlasitost hovoru, přijímaného přenosu a pozadí zvlášť. U neaktivního posuvníku uvidíš důvod ztišení. Nastavená hlasitost zůstane zachovaná. Hlasitost jednotlivých lidí se řídí jejich profilem, v dočasné místnosti platí jen do odchodu.
- **Plovoucí lištu** zapni ve směšovači nebo minimalizuj BitWave při hovoru či vlastním sdílení. Lištu přesuneš za vlnu vlevo. Křížek zavře jen lištu. Při sdílení celého monitoru mohou lištu na něm vidět i ostatní.
- Kliknutím na sloupce u rozlišení otevřeš stav přenosu s doporučením a podrobnými údaji. Šedé sloupce znamenají, že pro hodnocení chybí údaje.
- Profil **Auto, Práce, Hry, Filmy nebo Úsporný** vyber v náhledu zdroje. Uloží se při spuštění sdílení. Tlačítko **Zrušit** zachová původní profil. Během sdílení se volba profilu přes **Kvalita** (v úzkém okně **…**) použije a uloží ihned. Ve stejné nabídce otevřeš **Výkon videa**. Vlastní nastavení místnosti má přednost.
- V **Nastavení → Sdílení obrazovky → Základní** najdeš profil, rozlišení, snímkovou frekvenci, zvuk a nahrávání. Kodek, enkodér, datový tok a barvy najdeš na kartě **Pokročilé**. Pro jednotlivou místnost otevři **Video → Pokročilé nastavení obrazu**.
- Po zahájení sdílení vidíš zdroj a stav přenosu. Počet ostatních účastníků vyjadřuje členství v místnosti. Kdo se právě dívá na obraz, BitWave nezjišťuje. Pokud zůstaneš sám, snímání pokračuje a po připojení dalšího účastníka se přenos obnoví. Při zapnutém automatickém ukončení uvidíš zbývající čas.
- **Zobrazit náhled** a **Skrýt náhled** mění pouze tvůj místní náhled. Volba zůstane zachovaná při přepnutí místnosti do konce tohoto sdílení. V **Nastavení → Vzhled → Navigace** můžeš zapnout **Trvale zobrazovat statistiky přenosu**.
- **Ukončit sdílení** ponechá hovor aktivní. **Pozastavit…** otevře potvrzení. Po potvrzení BitWave ukončí snímání obrazu i zvuku aplikace, dokončí případný záznam a umožní sdílet někomu jinému. Stav mikrofonu se nezmění. Přes **Obnovit…** zkontroluj zdroj, případně znovu povol nahrávání a potvrď nové sdílení. Záznam pak spusť ručně.

### Živé sdílení a povolení nahrávání

V Nastavení → Sdílení vyber filtr obrazu, hlasitost aplikace (0–200 %) a případně mono. Během přenosu změny potvrď tlačítkem Použít změny. Sdílení zvuku zapni při výběru okna. Zvuk mikrofonu ani ostatních účastníků se do záznamu nepřidává.

Před zahájením přenosu vyber monitor nebo okno. Přepínač **Povolit nahrávání všem** je ve výchozím stavu vypnutý. Bez povolení sdílejícího nemůže v BitWave nahrávat nikdo, ani sám sdílející. Povolení platí i pro diváky, kteří se připojí později. Při změně zdroje nebo novém sdílení ho musíš zapnout znovu.

**V každé místnosti může nahrávat vždy jen jeden účastník, včetně sdílejícího.** Po povolení se záznam nespustí automaticky. Na liště zvol **Nahrávat** (na úzké liště **REC**). Při souběhu získá místo první žádost, kterou zpracuje BitWave u sdílejícího. Ostatní na liště uvidí jméno nahrávajícího. Tlačítko **Nahrávat** se jim znovu zobrazí po skončení záznamu. Čekající žádost můžeš zrušit. Jakmile nahrávající zvolí **Zastavit záznam** (na úzké liště **Stop**), odejde nebo zápis selže, místo se uvolní. Další zájemce musí znovu kliknout na **Nahrávat**.

Pokud potvrzení žádosti nedorazí do osmi sekund, žádost vyprší. Opožděné potvrzení samo záznam nespustí. Jakmile je místo volné, můžeš znovu zvolit **Nahrávat**.

Po potvrzení žádosti se do MKV uloží obraz od prvního klíčového snímku. Pro MP4 použij **Nastavení → Sdílení obrazovky → Základní → Místní nahrávání**. Každý najde svůj soubor v `%USERPROFILE%\Videos\BitWave`. Divák ukládá přijatý obraz a sdílený zvuk aplikace i při ztlumeném poslechu.

Na liště vidíš, kdo právě nahrává nebo čeká na obraz. Podrobnosti otevřeš kliknutím na stav nebo klávesami Tab a Enter. Při sledování zůstane po skrytí ovládacích prvků viditelný indikátor. Po přepnutí do jiné místnosti můžeš záznam zastavit na horní liště u názvu původní místnosti. Nastavení místního nahrávání se vztahuje k právě vybrané místnosti, i když máš hovor jinde.

Dokud nepřijde první klíčový snímek, lišta ukazuje čekání. Pokud v místnosti nejsou diváci, obraz se nemusí ukládat. Po zahájení zápisu se objeví **REC** s časem. Když nové snímky přestanou přicházet, stav se změní. Po dokončení souboru se v hlavním okně zobrazí výsledek i po ukončení sdílení.

Během přenosu klikni na stav nahrávání na liště. Změnu potvrď volbou **Povolit nahrávání všem** nebo **Zakázat nahrávání všem**. Zákaz zastaví probíhající záznam i případnou žádost. Během čekání na potvrzení diváků se neposílá nový obraz ani zvuk aplikace. Hovor pokračuje. Jakmile všichni potvrdí zastavení, přenos se obnoví. Pokud potvrzení nedorazí do osmi sekund, BitWave sdílení ukončí. Dosud uložené části souborů zůstanou účastníkům. Po opětovném povolení musí každý záznam spustit ručně. Pozastavením nebo ukončením sdílení povolení zanikne.

Výhradní nahrávání a změny oprávnění vyžadují kompatibilní verzi BitWave. Starší klienti, kteří změnu neumějí přijmout, od této verze povolení nedostanou. Omezení platí pro vestavěné nahrávání v BitWave. Nahrávání jiným programem, upraveným klientem nebo externím zařízením BitWave nezjistí ani nezablokuje.

Video se ukládá bez dalšího kódování ve formátu přenosu. Kvůli zarovnání snímků může soubor obsahovat několik řádků nebo sloupců navíc, například 1920 × 1088 při sdílení 1920 × 1080. MKV podporuje AV1, H.264, HEVC, VP8 a VP9. Při volbě MP4 se části s VP8 uloží do MKV. Změna kodeku, rozměrů nebo barevného režimu otevře další číslovanou část. Zvuk aplikace se ukládá jako AAC 48 kHz ve dvou kanálech. Při přetížení zápisu se nahrávání zastaví a sdílení pokračuje.

<!-- release -->
BitWave 0.97.0 · Logování a správa protokolů

- V **Nastavení → Logování → Události** můžeš vybrat oblast, hledat v záznamech a filtrovat podle závažnosti, období a spuštění.
- Všechny oblasti sdílejí jeden denní soubor. Výchozí limity jsou 7 souborů, 7 dní a 5 MiB denně. Před změnou limitů, která by odstranila záznamy, uvidíš její dopad.
- V **Úložišti** najdeš využité místo, seznam denních souborů a export vybraných událostí do ZIP.
<!-- /release -->

BitWave 0.96.5 · Obnova sdílení a měření videa

- Při opakovaném selhání H.264 nebo H.265 klient znovu dohodne AV1 s účastníky. Předvolba zůstane uložená. Po změně spojení nebo formátu se staré snímky H.264 a H.265 zahodí.
- Automatická fronta při 4K60 udržuje dva až tři rozpracované snímky. Při nedostatku paměti zůstává limit jeden snímek. Ručně zvolené profily fronty se nemění.
- Diagnostika uvádí použitý kodek u každého rozlišení. H.264 a H.265 ověřuje pro každou frekvenci zvlášť. Místní test 4K umožňuje zvolit kodek a minutu měření na režim.
- Test stability uvádí počet vynechaných snímků podle příčiny a rozestupy mezi dekódovanými snímky. H.264 měří SDR, AV1 a H.265 měří SDR i HDR. Úspěšné dokončení testu samo o sobě nezaručuje plynulých 60 FPS.

BitWave 0.96.4 · Volba kodeku pro sdílení obrazovky

- V nastavení videa lze vybrat AV1, H.264 (AVC) nebo H.265 (HEVC). Vlastní volba pro místnost má přednost před globální. Výchozí zůstává AV1.
- H.264 používá SDR 8 bitů. H.265 podporuje také SDR 10 bitů a HDR 10 bitů. Oba nové kodeky potřebují hardwarové kódování u odesílatele a hardwarové dekódování u příjemců přes DirectX 12.
- Účastníci ověří společné rozlišení, barvy a frekvenci. Pokud nový kodek někdo nepotvrdí, BitWave vybere společný režim AV1, včetně dostupné zálohy na CPU. Uloženou předvolbu tím nezmění.
- V diagnostice lze zkontrolovat možnosti zdroje pro každý kodek. Test GPU posílá místní umělé snímky přímo z enkodéru do dekodéru.

BitWave 0.96.3 · Kompatibilita AV1 přes DirectX 12

- Enkodér respektuje povinnou automatickou segmentaci a volí podporovanou transformaci zvlášť pro každý typ snímku. Oprava vychází z hlášení RTX 5070 Ti s ovladačem 621.47.
- Pokud chybí hardwarové kódování nebo dekódování AV1, BitWave nabídne pro příslušný směr libaom na CPU. Sdílení se přizpůsobí společným možnostem účastníků bez přepsání uložených předvoleb. Grafická karta s DirectX 12 je dál potřeba pro zpracování a zobrazení obrazu.
- Záložní režim používá SDR 8 bitů, nejvýše 1080 řádků, šířku do 4096 bodů a 15, 24 nebo 30 FPS. Skutečná plynulost závisí na výkonu procesoru. Pro 4K, 60 FPS a HDR je potřeba odpovídající hardwarová podpora.
- Když se enkodér nespustí ani v jednom testovaném režimu, nastavení ukáže problém s AV1 místo chyby rozlišení monitoru.
- Samostatná diagnostika přidává Test GPU. Na každé kartě vyzkouší 60 kombinací a na podporovaných režimech prověří i přenos umělého obrazu přes enkodér a dekodér. Podpora závisí na konkrétní GPU a ovladači.

BitWave 0.96.2 · Sjednocené kontextové nabídky

- Nabídky zpráv, příloh, místností a členů mají stejné ikony, rozestupy a zvýraznění. U podnabídek šipka ukazuje, na které straně se otevřely.
- V editoru najdeš ve stejném stylu také opravy pravopisu, zmínky, možnosti vložení a akce pro dlouhé zprávy.
- Nabídka ikony vedle hodin přebírá barvy aplikace. Při vysokém kontrastu zůstává systémový vzhled Windows.

BitWave 0.96.1 · Nabídky místností a Fluent Navigation

- Pravým tlačítkem na místnosti otevřeš nabídku ve stylu chatu. Na Domů ji najdeš také pod třemi tečkami. Uloženou místnost můžeš přidat k oblíbeným nebo přesunout do složky. Fajfka ukazuje aktuální umístění.
- Přátelé a soukromé zprávy jsou společně v hlavním okně. Tužkou vybereš příjemce a můžeš rovnou psát. Ctrl + K hledá v otevřeném chatu.
- Při návratu k místnostem zůstane filtr i pozice v seznamu. Plus nabídne pozvánku, vytvoření místnosti nebo veřejné hledání.
- Mikrofon a poslech ovládáš u hovoru i při rozbalené navigaci. Nastavení si pamatuje poslední otevřenou kartu aplikace.

BitWave 0.96.0 · Fluent Navigation

- Na levé liště mají Domů, Místnosti a Přátelé a zprávy stálá místa. Plus otevře volbu mezi pozvánkou, založením místnosti a hledáním veřejné místnosti. Při návratu zůstane filtr i pozice v seznamu.
- Ctrl + K hledá v chatu, který vidíš. Přátele najdeš pod oběma jmény. Tužkou vybereš příjemce a můžeš rovnou psát.
- Mikrofon a poslech ovládáš u hovoru nebo na kompaktní liště. Ke sdílení v jiné místnosti se vrátíš přes název hovoru. Akce Kopírovat pozvánku přesně říká, co udělá.
- Nastavení si pamatuje poslední kartu aplikace. V obou nastaveních Enter otevře první výsledek a Esc zruší hledání.

BitWave 0.95.0 · Přátelé a zprávy

- Jedna ikona dvou lidí otevře přímo v hlavním okně záložky Zprávy a Přátelé. Šipkou se vrátíš do místnosti nebo na domovskou obrazovku. Hovor a sdílení pokračují.
- Zprávy řadí konverzace podle poslední zprávy. Náhledy respektují nastavení soukromí a při sdílení monitoru se skryjí. Kliknutím na upozornění otevřeš příslušný chat.
- V Přátelích najdeš žádosti, stav kontaktů i lidi z právě otevřené místnosti. Z profilu můžeš napsat nebo zavolat. Pouhé prohlížení profilů ponechá zprávy nepřečtené.
- BitWave si po restartu pamatuje zvolenou záložku. Při přepínání se rozepsané zprávy řídí volbou ukládání konceptů.

BitWave 0.94.0 · Přehlednější nastavení

- V nastavení aplikace stiskni Ctrl + F. Hledání funguje i bez diakritiky a otevře příslušnou skupinu voleb. Spouštění najdeš v obecných volbách, animace u vzhledu a zvukové pozadí u hlasu.
- Při odchodu z rozpracovaného nastavení zabezpečení nebo kvality sdílení můžeš změny potvrdit, zahodit nebo se vrátit. Ani náhlé ukončení přenosu nepotvrdí návrh kvality automaticky.
- Patička ukazuje průběh ukládání a nabízí opakování při chybě zápisu. Trvalá komprese podpisů vyžaduje samostatné potvrzení.
- V nastavení místnosti uvidíš převzaté hodnoty i účinek výjimek pro oznámení. Osobní úpravy můžeš uložit a pokračovat. Jméno, avatar, popis a banner mají společný náhled před zveřejněním.

BitWave 0.93.0 · Plynulejší sdílení obrazovky

- Profily Práce, Hry a Filmy si pamatují vlastní rozlišení, FPS, datový tok, režim adaptace, barvy a prioritu GPU. Nastavení konkrétní místnosti má dál přednost.
- Při sdílení od 1440p a 45 FPS může BitWave při dostatku videopaměti připravit změnu kvality AV1 na pozadí. V nastavení výkonu lze zapnout volbu Šetřit videopaměť při sdílení.
- Hlas má při zahlcení spojení přednost před dalším snímkem. Zvuk sdílené aplikace se přizpůsobuje časování obrazu odděleně od mikrofonu.
- V podrobnostech videa uvidíš odhad zpoždění od zachycení po předání rozhraní příjemce a případná omezení starších klientů. Měření celé cesty vyžaduje verzi 0.93.0 nebo novější u všech účastníků.
### Jak ověřit sdílení ve verzi 0.93.0

1. V nastavení výkonu spusť test **Zátěž GPU**. U SDR a HDR porovnej počet dokončených snímků, mezery nad 25 ms, nejdelší interval a špičku VRAM. Opakuj se zapnutou volbou **Šetřit videopaměť při sdílení**. Test používá generovaný obraz a souběžný převod druhé textury. Nezahrnuje síť, snímání plochy ani zátěž konkrétní hry.
2. Na dvou počítačích otevři stejnou soukromou místnost. Sdílej okno s videem a zvukem aplikace. Po navázání spojení otevři u příjemce podrobnosti videa. Porovnej čas od převzetí snímku s časem od začátku zachycení. Měření používá relativní hodiny obou aplikací a jako odhad nejistoty polovinu doby obousměrného přenosu. Nezahrnuje skenování displeje ani fyzický výstup reproduktorů.
3. Ověř opakované zastavení a spuštění, přepnutí rozlišení, výpadek sítě a návrat obrazu. Po příchodu staršího klienta se časové značky z videa vynechají. Při chybějících značkách se synchronizace zvuku řídí místním zpožděním.

BitWave 0.92.0 · Hovory ve 48 kHz

- Hovory v místnostech i mezi přáteli používají Opus s cílovým tokem 64 kb/s. Zvuk sdílené aplikace má samostatnou stereo stopu s cílem 192 kb/s. S každým účastníkem se formát dohodne zvlášť. Starší klienti dál používají PCM.
- Pro každý příchozí hlas se délka vyrovnávací paměti mění podle kolísání příchodu paketů. Pokud chybí snímek, přehrávač využije opravná data z dalšího paketu, když jsou k dispozici. Jinak krátký výpadek překlene odhadem zvuku.
- Kliknutím na ukazatel spojení v hlasovém panelu zobrazíš pro jednotlivé účastníky formát přenosu, datový tok a statistiky přehrávání. Údaje zůstávají na zařízení.
BitWave 0.91.1 · Fluent Composer 2.0

- V místnostech, soukromých zprávách i vedle sdíleného obrazu začíná textové pole na stejné výšce. Enter v prázdném poli ho nezvětší. Po smazání obsahu se pole vrátí na jeden řádek.
- Při psaní se pole zvětšuje podle zalomení textu. Zachová odstavce i odsazení. Tlačítka se zarovnávají podle textu pod lištou formátování, našeptávačem a náhledem.
- Odesílání je dostupné po zadání textu nebo přípravě přílohy. Nápověda kláves se zobrazí při psaní a respektuje nastavení odesílání. Ve výchozím režimu Ctrl + Enter vloží nový řádek a Enter odešle zprávu.
- Součástí vydání je i přechod na FFmpeg AV1 z verze 0.91.0. Pro sdílení obrazovky doporučujeme aktualizovat všechny účastníky.

BitWave 0.91.0 · FFmpeg AV1

- Sdílení obrazovky používá pro kódování, čtení i dekódování AV1 knihovny FFmpeg přes DirectX 12. Podporuje SDR i desetibitové HDR. Komponenty jsou součástí aplikace.
- V nastavení výkonu vidíš verzi libavcodec a aktuální index kvantizace. Datový tok je cílová hodnota a při prudké změně obsahu může kolísat.
- Pro sdílení aktualizuj obě strany. Starší verze nemusejí rozpoznat strukturu snímků vytvořených FFmpeg.

BitWave 0.90.1 · Sdílení obrazu při rozdílné rychlosti připojení

- Pokud se zpomalí všechny cesty, automatická regulace využije i dobu odesílání snímků. Při silném zahlcení může dříve přejít na nižší rozlišení. Ručně zvolený datový tok zůstává pod kontrolou uživatele.
- Při přímém spojení s různě rychlými diváky může BitWave posílat pomalejšímu divákovi úspornou variantu obrazu. Vyžaduje kompatibilní klienty a dostatečnou rezervu GPU. Při nedostatku výkonu se vrátí ke společnému obrazu.
- Při změně rozlišení může dekodér krátce ponechat prostředky předchozího formátu v paměti GPU. Po návratu ke stejnému formátu je znovu využije.
- V nastavení výkonu videa lze spustit půlhodinové měření plynulosti a zkopírovat výsledky jako CSV. Záznam neobsahuje obraz ani obsah chatu.

Postup pro [opakovatelný test na dvou počítačích](../../docs/Video-Trial.md).

BitWave 0.90.0 · Obnova kvality sdíleného obrazu

- Automatické režimy si krátce pamatují předchozí stabilní nastavení. Po uvolnění front mohou zrychlit návrat k původnímu cíli, pokud odtok videa a čerstvá hlášení všech diváků potvrdí, že je přenos stabilní. Při dalším přetížení rychlou obnovu pozastaví.
- Při rychlém vyprazdňování front BitWave krátce odloží další snížení rozlišení. Omezení kvůli zatížení GPU platí dál.
- V přehledu výkonu najdeš podíl vynechaných snímků a počet diváků, od kterých máš měření. Počítají se mezery v ověřeném pořadí obrazu před dekódováním včetně snímků přeskočených při opravě. Údaje o ztrátách paketů celého spojení QUIC zůstávají pro síťovou diagnostiku a výběr cesty.
- Starší klienti dál přijímají video. Bez úplné zpětné vazby se cílový tok obnovuje opatrněji. V manuálním režimu síť nastavený cíl nemění.

BitWave 0.89.9 · Adaptivní přenos při přetížení

- Pokud se zaplní všechny odesílací fronty, automatické režimy počkají s dalším kódováním na volné místo. V přehledu výkonu najdeš také příjem videa hlášený diváky a průběžný rozpočet relay.
- Při krátkém snížení rozlišení může zůstat připravený jeden předchozí enkodér. Při tlaku na paměť GPU se uvolní.
- Test **Změny kvality** měří mezery při přechodu mezi 4K a 1080p i odchylku jasu před převodem HDR do SDR. Pro porovnání můžeš zvolit vlastní PNG nebo JPEG.

BitWave 0.89.8 · Stabilnější sdílení obrazu

- Při přetížení pomocníka dostanou přednost dostupné cesty. Odesílání souborů nezvyšuje měřený tok videa pomocníka.
- Síť a GPU mají samostatná omezení. Návrat na 60 FPS zohledňuje společný formát včetně přechodu z HDR na SDR.
- Graf porovnává video s cílem platným během měření. Další cíl uvidíš při najetí na vzorek.
- Test změn kvality ověřuje i zachování tenkých tahů písma v pěti fázích přenosu. Vyžaduje odpovídající verzi BitWave.Media.dll.

BitWave 0.89.7 · Obnova kvality sdíleného obrazu

- Při ztrátách bez plných front se tok mění plynule. Občasné vynechání snímku na GPU už samo nezablokuje návrat k 60 FPS. Kvalita nejdřív obnovuje rozlišení, Plynulost snímkovou frekvenci.
- Změna automatického režimu zachová odhad přenosu. Klient sníží podíl problémového pomocníka a průběžně ověřuje, zda už lze zvýšit tok.
- Ve výkonu videa najdeš graf cíle, skutečného toku a odhadu kapacity pro video. Místní předání snímků a jednotlivé fronty příjemců mají oddělené počty vynechání.
- Po testu GPU uvidíš i odchylku dekódovaného obrazu od syntetické předlohy. Během hovoru ani sdílení se tento test neprovádí.

BitWave 0.89.6 · Adaptivní datový tok

- V nastavení sdílení a v osobních volbách místnosti najdeš režimy Kvalita, Vyvážený, Plynulost a Manuální. Dosavadní limit zůstane zachovaný. Doporučený tok podle rozlišení, FPS a barev použiješ jedním kliknutím.
- Vyšší odezva nebo vynechaný snímek na GPU samy o sobě nesníží cíl datového toku. Po odeznění přetížení se kvalita vrací po krocích.
- V přehledu výkonu videa porovnáš nastavený limit, cíl, skutečný tok a poslední změnu. Zvlášť uvidíš zátěž GPU a ztráty ve frontách sítě.

BitWave 0.89.5 · Automatická detekce monitoru a AV1

- Při výběru zdroje uvidíš aktuální frekvenci a stav HDR. V nastavení sdílení najedeš myší na údaje monitoru a zobrazíš jeho režimy ve Windows.
- Posuvník nabízí výšky odpovídající monitoru. Výstup zachovává poměr stran snímané plochy. U oken se dál přizpůsobuje jejich velikosti.
- BitWave ověří AV1 na GPU pro konkrétní rozlišení, barvy a frekvence až do 60 FPS. Omezení monitoru platí jen pro přenos. Při přesunu okna mezi monitory zůstane uložená volba zachovaná.

BitWave 0.89.4 · Volba rozlišení sdíleného obrazu

- V aplikaci i v místnosti posouváš rozlišení po stupních 1080p, 1440p, 2160p, 2880p a 4320p až do velikosti zdroje. Pokud má zdroj jinou nativní výšku, najdeš ji na konci posuvníku.
- Při najetí na posuvník uvidíš přesné rozměry. Menší okno dál sleduje živé změny velikosti a zachová poměr stran.

BitWave 0.89.3 · Stabilnější chat a úspornější animace

- Bubliny obrázků a GIFů využijí správný poměr stran už před načtením náhledu. V místnostech i soukromých zprávách se šířka přizpůsobí také popisku a reakcím.
- Chat znovu využívá rozložení nezměněných zpráv. Při čtení starší historie drží pozici i po úpravě zprávy výše nebo změně výšky záhlaví.
- Polární záře má vlastní časování. Skryté animace se pozastaví. GIF, který zmizel z obrazovky, po návratu spustíš tlačítkem ▶.
- V Nastavení → Chat a zprávy → Diagnostika chatu a problikávání uvidíš využití mezipaměti, čas vykreslování a korekce polohy. Měření zůstává v paměti bez obsahu zpráv.

BitWave 0.89.2 · Animované GIFy z panelu Windows

- Při vložení přes Win + tečka dá BitWave rozpoznanému GIFu z GIPHY přednost před statickým náhledem. Pokud se animaci nepodaří získat, zobrazí se upozornění.
- V místnostech i soukromých zprávách se GIF přehraje už v náhledu před odesláním. Zmenšení náhledu nemění odesílanou animaci.
- Při opakovaném vložení se použije pouze ověřená animace z místní mezipaměti. Příjemce GIF dostane přímo ve zprávě.

BitWave 0.89.1 · GIFy a obrázky v obou chatech

- Smajlík v místnosti i soukromé konverzaci otevře systémový panel Windows. Nové GIFy se přehrávají přímo ve zprávě. Když GIF zmizí z obrazovky, zastaví se. Po návratu ho spustíš tlačítkem ▶.
- Obrázky ze schránky, z Průzkumníku a z přetažených souborů uvidíš před odesláním jako náhledy. Podporované obrázky se posílají přímo v chatu.
- Při vložení samostatného odkazu z GIPHY BitWave použije šifrovanou místní kopii nebo GIF stáhne. Mezipaměť lze vymazat v Nastavení → Úložiště.
- KLIPY bylo odstraněno. Staré zprávy si zachovávají popisek, označení média a původní podpis.

BitWave 0.89.0 · Přesnější český našeptávač

- Chytrý režim kombinuje opravy překlepů, slova a pokračování vět. Zohlední až čtyři předchozí slova, časté záměny písmen i sousední klávesy. V nastavení vyber QWERTZ nebo QWERTY.
- Přibyly oblíbené fráze, vlastní slovník pro každou místnost a možnost zapomenout konkrétní předvolbu. Volitelné návrhy podle dění v místnosti reagují na hovor, mikrofon, sdílení a stahování jen v otevřené místnosti.
- Alt + 1 až 3 přijme viditelný návrh. Skrytou volbu nejprve zobrazí. Tab použije vybraný návrh, Ctrl + → přidá jedno slovo pokračování. Esc nabídku skryje a Ctrl + Z obnoví původní text.
- Vše funguje bez lokální i cloudové AI, bez odesílání rozepsaného textu a bez čtení historie zpráv. Automatické opravy a kontext hovoru jsou ve výchozím nastavení vypnuté.

BitWave 0.88.0 · České doplňování slov a vět

- Chytrý našeptávač řadí česká slova podle četnosti a předchozích slov. Přibyly běžné věty pro chat a pravidla pro shodu podmětu s přísudkem i při změně slovosledu. Gramatiku vždy potvrzuješ.
- V nastavení připojené místnosti najdeš Moje zkratky v této místnosti. Mají přednost před společnými zkratkami a vidíš je jen ty. Zkratky i volitelné řazení návrhů se ukládají šifrovaně na pozadí.
- Tab přijme celý návrh. U delších pokračování přidá Ctrl + → jen jedno slovo. Zkratku připomene lišta, když je na ní dost místa. Úzký chat s jednořádkovým editorem se posouvá po řádcích.
- Vše funguje bez lokální i cloudové AI. Používají se veřejné četnosti slov a pravidla. Našeptávač neprochází historii zpráv.

BitWave 0.87.0 · České návrhy bez AI

- V Nastavení → Chat a zprávy → Našeptávač vyber základní nebo chytrý režim. Upravíš i počet návrhů, prodlevu, animaci a náhled za kurzorem.
- V chytrém režimu pomáhá český slovník, četnosti, dvojice a trojice slov i pravidla pro vybrané obraty. Diakritiku podle kontextu a gramatické návrhy vždy potvrzuješ. Volitelné automatické opravy jednotlivých slov jsou opatrnější.
- Tab přijme celý návrh. Ctrl + → přidá jedno slovo pokračování. Šipkami nahoru a dolů návrh vybereš, Esc jej skryje a Ctrl + Z změnu vrátí. Odesílá se jen potvrzený text.
- Vlastní zkratky jsou společné pro všechny chaty. Volitelné řazení podle přijatých a skrytých návrhů je vypnuté. Po zapnutí lze oddělit uložené místnosti nebo používat společné pořadí. Preference můžeš smazat odděleně od zkratek.
- Návrhy nevyžadují model AI ani připojení. Zkratky a počítadla se ukládají šifrovaně na zařízení. Historie chatu se pro návrhy nepoužívá.

BitWave 0.86.2 · Našeptávač

- Nad rozepsanou zprávou se zobrazí až tři české návrhy. Za kurzorem uvidíš pokračování, které do zprávy přidáš kliknutím nebo klávesou Tab.
- Návrhy procházej šipkami nahoru a dolů. Esc je skryje, Ctrl + Z vrátí přijetí. Zprávu stále odešleš svou obvyklou zkratkou bez nepotvrzeného pokračování.
- V Nastavení → Chat a zprávy → Našeptávač můžeš samostatně vypnout doplňování slov a vět nebo celou lištu. Opravy pravým tlačítkem a přes Ctrl + mezerník zůstávají dostupné.
- Vše se počítá na zařízení z českého slovníku, četností a běžných obratů. Našeptávač nečte historii zpráv a nevyžaduje internet.

Návrhy se zobrazují na konci textu v místnostech, soukromých chatech, u popisků a při úpravě zprávy. Vyzkoušej napsat „Jasně, pošlu ti poz“ a potvrdit slovo „pozvánku“. Další Tab může doplnit „hned po práci“. Věty vycházejí z místní sady českých obratů a reagují na rozepsaný konec. Nejde o generativní model. Našeptávač vynechává rozpoznané odkazy, kód a zmínky. Je součástí kontroly pravopisu.

BitWave 0.86.1 · Přesnější české opravy

- Návrhy rozlišují vlastní jména a zkratky, podporují víceslovné výrazy a řadí výsledky podle typu překlepu i četnosti slova. Kontrola probíhá offline.
- Nabídku otevřeš pravým tlačítkem na slově nebo přes Ctrl + mezerník při psaní. Použij šipky, Enter pro potvrzení a Esc pro zavření. „Ignorovat v této zprávě“ nepřidá slovo do osobního slovníku. V něm můžeš nově hledat i bez diakritiky.
- Automatické opravy zůstávají volitelné. Kontrola chrání rozpoznané adresy, cesty a příkazy a při dalším psaní využívá už zkontrolované části textu. Ctrl + Z vrátí opravu.
Návrhy využívají také [četnosti českých slov](../../vendor/cs_CZ/FREQUENCY.md) z projektu FrequencyWords od Hermita Davea (OpenSubtitles 2018, [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/)). Slovník a četnosti jsou součástí programu i místního exportu. BitWave pro řazení návrhů neshromažďuje zprávy ani historii psaní.

BitWave 0.86.0 · Český pravopis

- Modrá vlnovka upozorňuje na diakritiku, červená na neznámé slovo. Kliknutím pravým tlačítkem vybereš opravu nebo přidáš slovo do osobního slovníku. Kontrola běží na zařízení i bez připojení.
- Nastavení → Chat a zprávy → Pravopis platí pro místnosti, přímé zprávy, popisky i úpravy. Výchozí kontrola vynechává kód, odkazy, e-maily a přezdívky.
- Automatické doplňování diakritiky a opravy překlepů můžeš zapnout samostatně. Oprava se provede po napsání mezery. Ctrl + Z obnoví původní slovo.

Kontrola používá český [slovník Hunspell z LibreOffice](https://github.com/LibreOffice/dictionaries/tree/b3a1c0be50d1ad0b404070124463fb4af90bbe39/cs_CZ) s místním zpracováním českých předpon a přípon. Původní slovník, pravidla a [licence GNU GPL](../../vendor/cs_CZ/README_cs.txt) jsou dostupné v nastavení u osobního slovníku v části „O českém slovníku a licenci“. Osobní slovník se do tohoto ZIPu nepřidává. Až 4 096 vlastních slov zůstává šifrovaně v souboru `spelling.dpapi` v místním profilu.

Návrhy překlepů pracují s jedním chybějícím, přidaným nebo zaměněným písmenem a přehozením sousedních písmen. Automatika je opatrnější. U překlepů zkouší jen zdvojená písmena a přehozené dvojice. Platné tvary jako „rada“ a „ráda“ nerozlišuje podle významu věty. Vložený text se automaticky nepřepisuje.

BitWave 0.85.23 · Formátování v editoru

- Tlačítkem Aa zobrazíš nebo skryješ nástroje přímo v horní části vstupního pole. Při psaní i po použití nástroje zůstane ručně otevřená lišta na místě.
- V menším editoru se nástroje rozdělí do dvou řad. Při nedostatku místa je procházíš šipkami na liště.
- V Nastavení → Chat a zprávy můžeš zapnout trvalé zobrazení nebo automatické zobrazení při výběru textu.
BitWave 0.85.22 · Akce u zpráv

- Při najetí se jemně zesvětlí a orámuje pouze bublina. Po přechodu z hledání nebo citace ji označí výraznější okraj.
- Vedle zprávy se objeví reakce, odpověď, u vlastních upravitelných zpráv také tužka a další možnosti pod třemi tečkami. V úzkém panelu zůstanou reakce a tři tečky. Smazání vyžaduje potvrzení.
- Přes tři tečky můžeš kopírovat obsah, odkaz na zprávu nebo ji připnout. Odkaz vlož do vyhledávání ve stejné místnosti nebo pošli jako samostatnou zprávu. Otevře se jen v místní historii dané místnosti. Odkaz neobsahuje pozvánku ani přístupový klíč.

BitWave 0.85.21 · Fluent Message 3.0

- Hodiny u vlastní zprávy znamenají čekání, fajfka předání do fronty. Profilový obrázek se posouvá k poslednímu potvrzenému doručení a přečtení dané osoby. Šedý okraj označuje doručení, mentolový s fajfkou přečtení. Po kliknutí na čas nebo potvrzení uvidíš přímo pod zprávou i lidi, jejichž obrázek se už posunul dál. Starší potvrzení zůstanou označená dvojitou či mentolovou fajfkou.
- V Nastavení → Chat a zprávy → Soukromí · Potvrzení zpráv zvolíš, jestli potvrzovat doručení, přečtení a jeho přesný čas. Výchozí je jen doručení mimo veřejné místnosti. V režimu Neviditelný se žádná potvrzení neposílají. Přečtení vyžaduje zobrazení rozbalené zprávy v aktivním chatu po dobu alespoň 850 ms.
- Potvrzení se posílají autorovi šifrovaným spojením. Platí jen pro konkrétní verzi zprávy. Úprava původní potvrzení nepřenáší. Starší klienti potvrzení neposílají. Chybějící potvrzení neznamená, že zpráva nedošla.
- Přehled je dočasný a drží až 1 024 verzí na konverzaci. Po zavření relace se neobnovuje z historie, záloh ani z místního počítadla nepřečtených zpráv. Zobrazení zprávy s přílohou nepotvrzuje stažení souboru.

BitWave 0.85.20 · Fluent Chat 2.0

- Nastavení vzhledu nabízí styly Fluent, Minimal a Compact, řádkování, velikost písma a avatarů. V okně od 1 200 bodů můžeš táhnout za okraj panelu místností nebo členů. Dvojklik obnoví šířku.
- Dlouhé zprávy se rozbalují přímo v chatu. Panel Aa přidává nadpisy, seznamy a tabulky. Po vložení textu můžeš krátce změnit formát, dokud nezměníš text nebo schránku.
- Při zapnutém zachování konceptů se text uložených místností automaticky ukládá do šifrovaného souboru rooms.drafts na tomto zařízení. Přílohy, soukromé konverzace a dočasné místnosti se takto neukládají. Po odeslání se koncept vyprázdní.
- U vlastní zprávy dvojitá fajfka znamená, že alespoň jeden další klient oznámil stejnou verzi zprávy v historii. Nevypovídá o přečtení. V místnostech bez sdílené historie nemusí potvrzení přijít.
- Náhled odkazu využívá pouze adresu ze zprávy, žádný web se automaticky nekontaktuje.

BitWave 0.85.19 · Fluent Chat

- U vlastní zprávy zůstávají jméno a čas u avatara vpravo. Dlouhé odstavce se čtou zleva. Nadpisy a odstavce mají samostatné rozestupy. Původní text a podpisy zůstávají zachované.
- Dlouhý text se ve výchozím nastavení sbalí po 14 řádcích. Kliknutím na **Zobrazit celou zprávu** ho rozbalíš. Sbalování můžeš vypnout v **Nastavení → Chat a zprávy**.
- Označ text myší a stiskni **Ctrl + C** pro zkopírování výběru s formátováním. Pravé tlačítko nad textem nabízí také prostý text a podnabídku **Kopírovat jako…** s Markdownem, HTML a citací. Akce v místnosti respektují dostupná oprávnění.
- Tlačítko **Aa** otevře formátování i bez označeného textu. Nápověda u editoru se přizpůsobí zvolenému režimu odesílání.
BitWave 0.85.18 · Formátování ve všech chatech

- **Ctrl + V** zachová podporované formátování, odstavce i odsazení. **Ctrl + Shift + V** vloží původní text bez převodu. Přes **Ctrl + Alt + V** si zvolíš způsob vložení.
- BitWave rozpozná tabulky z různých aplikací podle struktury dat. Poradí si s HTML, sloupci oddělenými tabulátory i jednoduchými daty CSV. Obrázky ze vzdálených odkazů se samy nenačtou.
- Označený text můžeš formátovat přímo na liště editoru. **Ctrl + B** zapíše tučné písmo, **Ctrl + I** kurzívu, **Ctrl + Shift + X** přeškrtnutí, **Ctrl + E** krátký kód a **Ctrl + Shift + C** blok kódu. Pravé tlačítko na zprávě nabídne kopírování v různých formátech.
- Zpráva může mít až **16 384 znaků** včetně značek Markdownu. Delší text můžeš odeslat po částech nebo uložit a přiložit jako TXT. Náhled a sedm dalších voleb najdeš v **Nastavení → Chat a zprávy**. Výchozí volby platí pro všechny chaty.
- Pro dlouhé zprávy, formátování a nové nabídky souborů aktualizuj všechny účastníky. Starší zprávy zůstanou v původní podobě.

BitWave 0.85.17 · Psaní odstavců v chatu

- V místnostech i soukromých zprávách přidá **Ctrl + Enter** nový řádek. Zprávu nebo přílohy odešleš přes **Enter** nebo tlačítkem pro odeslání.
- V **Nastavení → Chat a zprávy** si můžeš zvolit odesílání přes **Ctrl + Enter** a nový řádek přes Enter. **Shift + Enter** vždy vloží nový řádek. Při výběru zmínky nebo emoji Enter potvrdí výběr. Vložení víceřádkového textu ani podržení klávesy nezpůsobí další odeslání.
- Pole roste podle počtu řádků a zalomení textu. Výchozí maximum je osm řádků, při sdílení obrazovky čtyři. Delší text můžeš posouvat. V nastavení můžeš automatický růst vypnout, vybrat maximum od 2 do 12 řádků nebo skrýt nápovědu kláves.
- Při přepínání otevřených chatů se zachová rozepsaný text i připravené přílohy. Tuto volbu můžeš vypnout. Po restartu se načtou předvolby editoru. Od verze 0.85.20 se text uložených místností může obnovit z místního šifrovaného konceptu.

Více příloh v chatu

- Přilož až 16 obrázků, videí a souborů najednou. Vyber je v dialogu přes **+** nebo **Soubor**, přetáhni do chatu nebo zkopíruj v Průzkumníku a vlož přes **Ctrl + V**. K výběru můžeš přidávat další položky.
- Nad zprávou má každá příloha vlastní náhled a křížek. Odebrání jedné přílohy zachová ostatní, rozepsaný text i odpověď. Pokud se všechny nevejdou, projdi je pomocí šipek. U souborů můžeš jednotlivě upravit platnost.
- Odeslání potvrď přes **Enter**, šipkou v místnosti nebo tlačítkem **Odeslat vše** v soukromé konverzaci. Přílohy se odesílají postupně jako samostatné zprávy. Popisek a případná odpověď patří k první příloze. Při chybě se fronta zastaví a už odeslané zprávy se neopakují.
- V místnosti můžeš kliknutím zvětšit náhled vloženého obrázku. U videa se zobrazí snímek se symbolem přehrávání, u dokumentu ikona souboru. Když Windows miniaturu neposkytne, uvidíš ikonu podle typu.

Sledování obrazovky s chatem vpravo

- Po přijetí obrazu se otevře velký přehrávač. Vpravo přepínáš mezi chatem a členy. Přetáhni dělicí čáru pro změnu šířky panelu. BitWave si ji pamatuje na tomto zařízení pro každou uloženou místnost. Dvojklik na čáru obnoví výchozí šířku.
- Dvojklik na video skryje nebo ukáže panel. Vrátíš ho i klávesou Esc. Při zavřeném panelu zůstává u videa počet nepřečtených zpráv. Tlačítkem Místnost se vrátíš k běžné navigaci.
- Lišty se po třech sekundách nečinnosti skryjí. Pohybem myši nad obrazem je znovu ukážeš. Kolečkem obraz přiblížíš až čtyřikrát, tažením ho posuneš a kliknutím na procenta přiblížení zrušíš. Hlasitost sdílené aplikace lze upravit odděleně od hlasů.
- Příchozí zprávy jsou vlevo a vlastní vpravo včetně soukromých konverzací.

Oznámení a rychlé akce ve Windows

- Najeď myší na ikonu BitWave na hlavním panelu. Pod náhledem okna můžeš otevřít nepřečtené zprávy, přijmout nebo odmítnout přímý hovor, ovládat mikrofon a poslech nebo zastavit sdílení.
- Ikony na hlavním panelu a u hodin upozorní na nové zprávy a hovory. Když je BitWave na pozadí, můžeš otevřít chat i z oznámení Windows.

Přílohy ze schránky

- V místnosti stiskni Ctrl+V nebo Shift+Insert pro vložení snímku obrazovky, obrázku nebo více souborů z Průzkumníka. V soukromém chatu klikni do pole zprávy a vlož soubory z Průzkumníka. Obrázky se tam přenášejí jako soubory.
- Videa se přenášejí jako soubory ke stažení. U nabídky si můžeš nastavit platnost.

Živá změna velikosti sdíleného okna

- Okno můžeš začít sdílet i při výšce pod 1080 px a měnit jeho rozměry během hovoru. Pro menší okna potřebují všichni diváci aktuální verzi.
- Minimalizace pozastaví obraz. Po obnovení se obraz znovu rozběhne. Zapnuté sdílení zvuku aplikace pokračuje i při minimalizaci.

Volitelné smazání profilu při odinstalaci

- Instalace i odinstalace probíhají pod tvým účtem bez žádosti o oprávnění správce. Výchozí složka je `%LOCALAPPDATA%\Programs\BitWave`.
- Spusť BitWave-win-Setup.exe a u rozpoznané instalace pro svůj účet zvol Odinstalovat… Zkontroluj verzi a složku a potvrď tlačítkem Odinstalovat BitWave. Pokud aplikace běží, nejdřív ji ukonči včetně ikony u hodin.
- Výchozí odinstalace ponechá osobní data. Pro jejich odstranění zvol **Smazat i všechna místní data BitWave**, klikni na **Pokračovat…**, potvrď, že rozumíš následkům, a zvol **Smazat a odinstalovat**. Návrat zpět volbu zruší.
- Smazání je nevratné. Pokud chceš později používat stejnou identitu nebo obnovit místnosti, nejprve je exportuj mimo profil. Profil pod tímto účtem Windows sdílejí i přenosné kopie. Odstraní se místní identita, klíče, kontakty, uložené místnosti, historie včetně příloh, nastavení a záznamy o přenosech.
- Zůstanou samostatné soubory stažené na disk, vlastní exporty a kopie zpráv u jiných účastníků. Zůstává také oddělená ochrana aktualizací proti návratu ke starší verzi. Instalační program nemaže nerozpoznané soubory. Případné nedokončené čištění oznámí.
- Novou volbu nabízí BitWave-win-Setup.exe i odinstalace z Nastavení Windows po instalaci nového spouštěče. Samotný balíček .bwupdate nemění spouštěč ani instalátor.

- Šipkami, Alt + ← a Alt + → nebo bočními tlačítky myši se vrátíš do navštívených otevřených místností a na Domů. Rozepsané zprávy i hovory zůstanou v původní místnosti.
- Z lišty přejdeš do hovoru, otevřeš statistiky sdílení nebo zastavíš vlastní vysílání i z jiného chatu.
- Zvonek otevře centrum oznámení. Označení upozornění za přečtená ani vymazání seznamu nemění stav zpráv v chatu. Seznam se neukládá na disk.
- Připínáček udrží hlavní okno nad ostatními. Volbu si BitWave zapamatuje. Centrum oznámení i připnutí najdeš také přes Ctrl + K.

- Z titulkové lišty zmizelo vyhledávací pole. Volnou plochou můžeš okno přetáhnout nebo dvojklikem změnit jeho velikost. Rychlé hledání otevřeš přes Ctrl + K i na obrazovce Domů.

- V záhlaví místností se nad seznamem pohybuje sinusová vlna s polární září. Zpomalená smyčka trvá při výchozí rychlosti 12 sekund. Záře se přizpůsobí motivu a při sbalení panelu se zastaví.
- V nastavení vzhledu můžeš vypnout pohyb, změnit intenzitu Acrylic nebo zapnout reakci vlny na hlas v aktuální místnosti. Při sdílení obrazovky a při omezení pohybu je záře statická.
- Nová zpráva nebo příchod člena aktuální místnosti krátce rozjasní vlnu podle nastavení oznámení.

- V záhlaví a za logem se plynule pohybuje polární záře. Mentolová sinusová vlna a modrofialové paprsky tvoří pětisekundovou smyčku. Potvrzení dokončení a znělka se přehrají jen jednou.

- S logem po úspěšném dokončení instalace, vytvoření přenosné kopie, aktualizaci nebo opravě zazní krátká znělka. Vypneš ji předem tlačítkem reproduktoru v horní liště instalátoru. Volba platí pro tento běh instalátoru a nemění hlasitost Windows. Při vypnutých animacích začne zvuk bez úvodní prodlevy.

- Po dokončení instalace tě přivítá krátká animace. BitWave můžeš spustit hned nebo instalátor zavřít. Pokud máš ve Windows vypnuté animace, uvidíš rovnou výsledný obrázek. Cestu ke složce najdeš u čísla verze.

- Nové ikony a krátké nápovědy v češtině i angličtině vysvětlují volby instalace, kontroly a obnovu souborů. Najeď na ovládací prvek myší nebo ho vyber klávesou Tab. Nápovědu skryješ klávesou Esc.
- Instalátor rozpozná existující instalaci a nabídne aktualizaci nebo opravu. Před opravou ukáže počet odlišných a chybějících souborů.
- V podrobnostech uvidíš grafickou kartu a podporu AV1 pro vysílání a příjem. Diagnostiku můžeš uložit bez údajů z profilu.
- Při selhání výměny souborů se instalátor pokusí obnovit původní soubory. Nastavení místností, klíče a historii oprava nemění.

Pro nový instalátor a spouštěč použij BitWave-win-Setup.exe. Aktualizace .bwupdate mění pouze klienta.


## Přizpůsobení místnosti

V připojené místnosti otevři **… → Nastavení místnosti**. V levém sloupci jsou dvě skupiny.

- **Jen pro mě** zahrnuje místní pojmenování, oblíbené, obnovení připojení, vzhled, oznámení, hovor, zvukové pozadí a video. Mezi těmito stránkami můžeš přecházet bez ukládání. **Uložit** potvrdí změny v celé skupině. Bez připojení jsou dostupné osobní volby pro uloženou místnost.
- **Pro členy místnosti** zahrnuje vlastní profil, společný vzhled, role a přístup. Přezdívku, avatar i ostatní sdílené změny potvrď přes **Zveřejnit**. Zveřejníš vždy jen otevřenou kartu. Přístup měníš přímo v jeho formuláři.

Při zavření nebo změně stránky s neuloženým návrhem můžeš pokračovat v úpravách nebo ztrátu návrhu potvrdit. **Zahodit změny** po potvrzení obnoví uložené osobní volby nebo poslední přijatou verzi karty. Při souběžné změně stejné karty nebo oprávnění si nejprve zkopíruj rozepsaný text.

- **Vzhled místnosti** nastaví název v záhlaví, čtyřznakovou značku, ikonu, banner, motiv s vlastní barvou, vzor chatu, průsvitnost, záři a volbu zvukového pozadí. Název v katalogu a osobní pojmenování se nemění. Vypnuté pozadí zůstane vypnuté.
- **Uvítání** obsahuje popis, uvítací text, pravidla a obrázek karty s pozvánkou. Karta je dostupná po vstupu. **Pozadí chatu** mění pozadí konverzace.
- **Profil a banner** doplní text o tobě, banner, barvu, pulzování a vstupní tón. Přezdívku a avatar najdeš v **Jméno a avatar**. Tón zazní při vstupu, pokud tě zařízení příjemce už zná a má povolená upozornění.
- **Emoji a zvuky** umožní přidat osm obrázků a vybrat vestavěné zvuky nebo až čtyři vlastní klipy WAV o celkové délce jedné sekundy. Vstupem je 16bitové PCM, mono či stereo, 12 až 96 kHz, do 1 MiB. V **O místnosti a profily** přehraješ zvuk jen u sebe. Samolepku odešleš po potvrzení jako běžný obrázek v chatu. Animace se v odeslané samolepce nezachová.
- Pro obrázky použij PNG, JPEG, GIF nebo WebP do 3 MiB. Klient je ořízne na střed. Statický banner má po úpravě 288 × 72 bodů a ikona 48 × 48. Animace mají poloviční rozměry a nejvýše čtyři snímky. Na kartě **Můj vzhled** můžeš ignorovat společný vzhled a uvítání nebo vypnout zvuky vybrané členy.

### Kdo smí měnit nastavení

Vlastník nové místnosti může přes **Role a práva** vytvořit až 12 rolí, upravit jejich jména, pořadí, symboly, barvy a přechody. Každé identitě může přidělit jednu roli. Bez přiřazení platí výchozí role. Změna přezdívky práva nemění. Pouze vlastník spravuje role a přístup. Každý člen smí upravovat jen svůj profil.

| Výchozí role | Vzhled a pozadí chatu | Uvítání | Emoji a zvuky | Sdílení obrazovky |
| --- | --- | --- | --- | --- |
| Administrátor | Ano | Ano | Ano | Ano |
| Moderátor | Ne | Ano | Ano | Ano |
| Člen | Ne | Ne | Ne | Ano |
| Host | Ne | Ne | Ne | Ne |

Odebrání oprávnění zastaví probíhající sdílení po přijetí změny. Vlastník může roli zakázat psaní nebo mikrofon. Nikdo nemůže zapnout mikrofon jinému členovi ani přepsat jeho zprávu.

### Moderování místnosti

Klikni pravým tlačítkem na člena nebo použij **Shift + F10**. Vlastník může přes **Spravovat roli** změnit přiřazení. V nabídce **Moderování** najdeš povolené zásahy. Před potvrzením zkontroluj jméno a ID profilu. Konkrétní zprávu skryješ přes **Možnosti zprávy → Skrýt zprávu v místnosti**.

| Výchozí role v nové místnosti | Proti komu může zasáhnout | Časový limit | Která omezení může zrušit |
| --- | --- | --- | --- |
| Vlastník | Všichni ostatní | Může zvolit i trvalé omezení | Všechna |
| Administrátor | Moderátor, člen a host | 30 dní | Vlastní a od nižších rolí |
| Moderátor | Člen a host | 24 hodin | Vlastní |
| Člen a host | Nikdo | — | Žádná |

Rozhoduje pořadí rolí a jejich oprávnění. Vlastník je upraví v **Role a práva → Moderování a důvěra**. Výchozí role nesmí mít moderátorská práva. U starších místností vlastník nová práva výslovně povolí. Trvalý zákaz vstupu, úplná historie a potvrzování vstupu jsou samostatná oprávnění.

Varování, odpojení z hovoru, zastavení sdílení a vykázání jsou krátkodobé zásahy. Pro delší omezení vyber zákaz psaní, příloh, reakcí, mikrofonu, sdílení nebo vstupu. Zásahy se sčítají. V **Nastavení místnosti → Moderování** lze každý zrušit zvlášť, včetně zákazu pro odpojený profil. Při změně rolí vlastník potvrzuje aktuální omezení. Opožděné zásahy ze staré verze pravidel se odmítnou. Po 96 nových zásazích může vlastník uvolnit místo opětovným potvrzením pravidel vstupu.

Klienti si předávají podepsané údaje o zásazích včetně identit, typu a času. Důvod se odesílá přímo dotčenému členovi, pokud je připojený. Soukromá poznámka zůstává u autora na zařízení. Místní historie uchovává až 512 záznamů, standardně 30 dní. Při otevření a za běhu se pročišťuje. Podepsaná pravidla a podklady potřebné pro synchronizaci mají vlastní dobu platnosti.

Ve standardním režimu platí poslední ověřený stav. **Přísné ověření nových připojení** vyžaduje kompatibilní klienty a dostupného vlastníka nebo pověřenou roli. Při rozdělení sítě se mohou jednotlivé skupiny dočasně lišit. Omezení platí pro daný profil a místnost. Novou identitu, upraveného klienta ani již uložené kopie dat nelze na dálku kontrolovat. Pro zneplatnění původních přístupových údajů použij v místnosti s heslem změnu hesla.

### Soukromá místnost se schvalováním vstupu

Při zakládání nové soukromé místnosti zapni **Schvalovat vstup**. Zvol jednu ze dvou úrovní ochrany. Stávající místnosti si zachovají původní přístup. Pro přechod založ novou místnost a sdílej novou pozvánku. Stará skupina tím nezanikne.

| Režim | Kdy musí být vlastník online |
| --- | --- |
| Chráněná | Při vstupu přes pozvánku, opětovném otevření místnosti a změnách členství. Připojení členové mohou po odchodu vlastníka pokračovat. Při rozdělení sítě znají pouze poslední doručená pravidla. |
| Maximální ochrana | Po celou dobu. Vlastník každé čtyři sekundy obnovuje potvrzení pro konkrétní profil, zařízení, spojení a revizi členství. Po 15 sekundách bez platného potvrzení klient ukončí přenosy a opustí místnost. |

Pozvánka umožňuje kontaktovat vlastníka a požádat o vstup. Před schválením žadatel nedostane seznam členů, adresy dalších účastníků, historii ani klíč místnosti. Potřebuješ aktuální verzi BitWave a přímé spojení přes UDP. Veřejné skupiny zprostředkovatelů TCP se pro tento režim nepoužívají.

1. Žadatel na obrazovce připojování klikne na otisky profilu a zařízení. Obě hodnoty se zkopírují do schránky.
2. Vlastník v **Nastavení místnosti → Členství a zařízení** porovná oba otisky s žadatelem přes jiný důvěryhodný kanál. Samotné jméno nikoho neověří. Žádost platí dvě minuty.
3. Pouze vlastník může zařízení schválit. Administrátor může ve výchozím nastavení přijetí doporučit. Toto oprávnění lze přidělit i jiné roli. Při odebrání oprávnění se doporučení zruší. Moderátoři mohou podle svých práv přístup dočasně pozastavit.
4. Vlastník může odebrat jedno zařízení nebo odvolat celé členství. BitWave změní komunikační klíč a obnoví spojení se zbývajícími zařízeními. Stav v nastavení platí pro místní ověřenou revizi. Oddělená část sítě přejde na nové klíče až po doručení změny. Dříve uložené kopie zůstanou čitelné.

Zákaz profilu platí i pro další zařízení se stejnou identitou. Volba **Povolit novou žádost** sama přístup nevrátí. Nový profil, obnovené zařízení i dočasná návštěva s novým klíčem vyžadují schválení. Ani upravený klient nemůže přimět ostatní klienty k přijetí samotné pozvánky jako členského oprávnění. Bez dalšího ověření nelze poznat, kdo stojí za novým profilem, ani zabránit schválenému členovi v předávání dat.

Klíč aktivní správy je vázaný na zařízení vlastníka. BitWave ho ukládá odděleně od historie a vynechává z přenosné zálohy profilu. Po pádu aplikace může původní zařízení potvrdit obnovený klíč historie. **Obnovu správy nastav ještě před ztrátou zařízení.** Bez předem připravené sady samotná záloha identity k převzetí správy nestačí.

### Obnova správy chráněné místnosti

Obnova funguje v obou režimech se schvalováním vstupu. Zachová identifikátor místnosti a návaznost na místní historii. Neobnoví zprávy ani soubory, jejichž poslední kopie se ztratila. Všichni účastníci potřebují verzi BitWave s podporou obnovy.

**Příprava na původním zařízení vlastníka**

1. Opusť místnosti a zachovej jejich místní kopie. V **Nastavení → Identita → Záloha** ulož šifrovanou zálohu profilu.
2. Na kartě **Obnova správy** vyber místnost a klikni na **Nastavit obnovu**. Zkontroluj zařízení, role a oprávnění. Pokud chceš při zavedení ochrany zachovat přístupy, výslovně potvrď jejich aktuálnost. Jinak bude nutné členy schválit a role přidělit znovu.
3. Doporučená sada vyžaduje při obnově identitu vlastníka a dva různé klíče ze tří. Osobní sada vyžaduje identitu a jeden klíč. Ulož každý soubor `.bwrecovery` na jiné bezpečné místo. Použij různá silná hesla o nejméně 12 znacích. Hesla, klíče a zálohu identity uchovávej odděleně od aktivního počítače.
4. Zvol **Připravit rozhodnutí** a po kontrole **Aktivovat novou správu**. Ulož aktuální certifikát a bezpečně jej předej členům. Obsahuje údaje pozvánky. Každý člen porovná otisk místnosti i správy s vlastníkem důvěryhodnou cestou a na kartě **Obnova správy** zvolí **Přijmout ověřený certifikát jako člen**.

**Po ztrátě nebo odcizení počítače**

1. Na novém zařízení obnov původní identitu ze zálohy ještě před prvním připojením. Načti poslední certifikát ze zálohy nebo od člena. Ověř jeho otisky a generaci u dalších členů.
2. Zvol **Obnovit správu nebo vyměnit klíče**. Člen s aktuální místní kopií může předat šifrovaný snímek registru a podepsaných pravidel bez historie, soukromých poznámek a komunikačního klíče. Při podezření na krádež ponech vstup uzavřený. Pokud stav chybí, je poškozený nebo rozporuplný, nelze spoléhat na úplnost zákazů. Při konfliktu nebo poškození vyžadují převzaté zákazy vstupu ruční zrušení.
3. Ulož novou sadu a připrav rozhodnutí. K potvrzení použij původní klíče. Držitelé mohou otevřít žádost na vlastním zařízení, ověřit otisk celé žádosti nezávislou cestou a vrátit podepsanou odpověď. Nikdy nepotvrzuj dvě různé žádosti pro stejnou generaci. Přechod ze tří klíčů na jeden vyžaduje všechny tři. Předání jinému profilu vyžaduje všechny tři klíče, souhlas obou profilů a nové ověření členů.
4. Po aktivaci ulož a rozešli nový certifikát, otevři původní místnost a ověř žadatele. Aktivace vymění klíč správy i komunikační klíč. Členové s ověřenou změnou odmítnou stará oprávnění. Při smazání místní kopie si BitWave ponechá ověřený certifikát kvůli ochraně před návratem ke starší správě.

**Hranice ochrany v P2P síti.** Oddělená část sítě může dál důvěřovat ztracenému počítači, dokud neobdrží ověřenou změnu. Podpisy samy neprokazují, že nikde neexistuje novější stav. Při zjištění dvou rozporných větví BitWave pozastaví přenosy. K rozhodnutí potřebuješ klíče poslední společné generace a členové musí rozhodnutí výslovně přijmout. Bez společné obnovovací sady se konflikt automaticky neodemkne. Současný formát podporuje až 32 kroků správy a certifikát do 512 KiB včetně dokladů konfliktu.

### Distribuovaná ochrana

Po zapnutí obnovy se třemi klíči můžeš v **Nastavení → Identita → Obnova správy** přidat čtyři nezávislé ověřovatele. Tři z nich musí potvrdit změny členství, rolí, moderování a správy. Každý klient včetně vlastníka musí průběžně ověřovat aktuální stav. Při rozdělení sítě na dvě dvojice se přenosy po vypršení potvrzení pozastaví. Pokud má kvórum pouze původní vlastník, obnova zatím nemůže skončit.

Ve verzi 2 potvrzují dosavadní i cíloví ověřovatelé úplný přenos omezení. Pro předčasné zrušení převzatého zákazu potřebuje vlastník vedle kvóra i dva souhlasy ze tří nezávislých držitelů schvalovacích klíčů. Každý vytváří svůj klíč na vlastním zařízení. Původní distribuované místnosti potřebují řízený převod uzlů přes `--witness-upgrade`.

Přechod vyžaduje nové ověření ostatních členů. Po aktivaci se nelze vrátit k offline správě. **Ztráta dvou uzlů může trvale znemožnit správu místnosti.** Nejdřív si přečti [postup spuštění, bezpečnostní předpoklady a chování při výpadku](../../docs/distributed-administration.md). Jde o první implementaci vlastního protokolu bez externího bezpečnostního auditu.

### Původ, synchronizace a obnova

Nové místnosti vážou zakladatele na identifikátor místnosti nebo na vlastníka přístupové epochy. Důkaz se předává uvnitř šifrovaného spojení. Podepsaná nastavení mají samostatný Merkle DAG s aktuálními záznamy. Každá změna odkazuje na předchozí verzi své karty, delegované změny navíc na konkrétní pravidla. Při souběhu vítězí vyšší revize a při shodě rozhodne otisk podpisu. Klient uchovává poslední ověřené verze, neúplná historie úprav designu se nedá použít jako auditní deník. Původní DAG zpráv se nemění.

Podpisy Ed25519 a ML-DSA-65 ověřuje každý klient. Vlastník nemusí zůstat online. Další člen s kopií může předat nastavení novému příchozímu. V režimu bez sdílené historie předává každý jen svůj vlastní profil. Uložená místnost ukládá nejvýše 24 rozšířených profilů a 128 přiřazení rolí. Soubory nastavení chrání stejný mechanismus jako historii.

Záloha místnosti ve formátu 5 obsahuje i podepsané nastavení. Starší zálohy jsou nadále čitelné. Pro návrat k právům vlastníka obnov také původní identitu. Při změně hesla stejným vlastníkem zůstanou role a vzhled zachované. Při převodu vlastnictví se obnoví výchozí nastavení. Ostatní členové mohou v nové epoše znovu zveřejnit svůj profil.

## Přechod na nový profil BitWave

Před prvním spuštěním si zazálohuj identitu a místnosti a ukonči starou aplikaci i v oznamovací oblasti. U přenosné verze rozbal celý ZIP včetně složky `media` do samostatné složky.

BitWave při prvním spuštění přejmenuje celou původní složku profilu na `%LOCALAPPDATA%\BitWave`. Identita, historie, nastavení i zašifrované soubory zůstanou beze změny. Původní verze přemístěný profil nenajde a může založit další. Pokud už existují obě složky, BitWave spuštění zastaví a ukáže jejich cesty. Než se rozhodneš, který profil ponechat, zálohuj obě složky zvlášť.

Nové zálohy mají přípony `.bwidentity` a `.bwroom`. Obnova dál přijímá `.wridentity`, `.wrwallet` a `.wrroom`. Síťové proměnné s předponou `BITWAVE_` mají přednost před původními názvy.

## Motivy, písmo a navigace

V **Nastavení → Vzhled** jsou tři stránky.

- **Motiv a písmo** mění barvy celé aplikace. Výchozí motiv je Fluent Dark. Další možnosti jsou Emerald, Ocean, Midnight, Graphite a OLED s černým pozadím. Přepínač **Vlastní barva zvýraznění** otevře výběr barvy. Příliš tmavý odstín se pro zobrazení zesvětlí. **Obnovit motiv** vrátí výchozí barvy bez změny písma a rozložení. Můžeš přepínat mezi Segoe UI a vestavěným písmem a upravit velikost textu zpráv v místnostech i soukromých chatech od 14 do 21 bodů.
- **Navigace** umožňuje vypnout titulkovou lištu BitWave a zvolit chování seznamu členů. Dvojklikem na volnou část titulkové lišty přepneš maximalizaci okna. Zavření okna respektuje nastavení oznamovací oblasti.
- **Chat** nastavuje výchozí pozadí, barevné zvýraznění vlastních zpráv, vzor a hustotu chatu. Volba **Dle motivu** přebírá barvy aplikace. V jednotlivých místnostech dál fungují osobní volby.

### Fluent Design a barvy

Kliknutím na logo BitWave v levém horním rohu rozbalíš názvy sekcí. Se systémovou titulkovou lištou použij tři vodorovné čáry. Bublina otevře místnosti, obálka soukromé zprávy a telefon členy s hlasovým chatem. Pod ikonou hodin je historie místností s rychlým hledáním. Přes ozubené kolečko otevřeš nastavení aplikace, přes tři tečky v záhlaví chatu nastavení místnosti.

Ve všech motivech používá záře barvu vybraného motivu nebo vlastní zvýraznění. Pozadí Acrylic kombinuje průsvitnou vrstvu s polární září uvnitř aplikace. BitWave vytvoří texturu jednou a znovu ji používá. Nemá v ní přístup k obsahu plochy Windows ani ostatních oken. V **Nastavení → Vzhled → Motiv a písmo** nastav intenzitu od 0 do 100 %. Výchozí hodnota je 80 %. Při 0 % zůstane jednobarevné pozadí.

Volba **Animovat záři** je ve výchozím nastavení zapnutá. Když ji vypneš, záře zůstane statická se zvolenou intenzitou. BitWave si volbu pamatuje po restartu. Animace respektuje nastavení **Omezit pohyb** v aplikaci i v místnosti. Při sdílení obrazovky, měření výkonu, minimalizaci nebo přepnutí do jiné aplikace se pozastaví. Úvodní obrazovka, chat, nastavení, přátelé a záhlaví dialogů sdílejí jednu texturu a společné časování. V instalátoru se vlna krátce pohybuje po otevření a při instalaci. Samotné video, fotografie a náhledy sdílení zůstávají bez barevného překryvu.

Čtvercové profilové fotografie jsou výřezem z původního obrázku. Data profilů a podepsaná historie zůstávají stejná.

| Šířka okna v logických bodech | Seznam místností včetně lišty | Členové a hlasový chat |
| --- | --- | --- |
| 860–999 | Lišta 60 bodů, seznam přes chat | Přes chat |
| 1 000–1 199 | 264 bodů | Volitelně 220 bodů |
| 1 200–1 439 | 296 bodů | Automaticky 244 bodů |
| Od 1 440 | 316 bodů | Automaticky 264 bodů |

Vlastní zprávy jsou vpravo a zprávy ostatních vlevo. Sloupec konverzace má nejvýše 900 bodů. Text v něm zabírá nejvýše 72 % šířky řádku, náhled fotografie 75 %. U delších vlastních zpráv je jméno nad prvním slovem a linka ho spojuje s portrétem napravo. Fajfka u reakce znamená, že jsi ji přidal i ty. Omezení šířky neplatí pro sdílenou obrazovku.

**Hlasový chat** ukazuje účastníky už před vstupem. Připojíš se se ztlumeným mikrofonem. Během hovoru rozklikni řádek kvality pro podrobnosti. U místnosti jde o nejvyšší naměřené hodnoty odezvy a ztrát odchozích paketů ze spojení QUIC. Pomlčka označuje chybějící měření. Kliknutím na člena s dostupnou identitou nastavíš jeho hlasitost. V dočasné místnosti úprava platí jen po dobu návštěvy. Soukromá zpráva a volání jsou dostupné u přátel.

Dekorativní animace se vypínají při omezení pohybu, na pozadí a během sdílení obrazovky. Stav hovoru a mluvícího člena zůstává viditelný.

### Rychlé hledání

Stiskni **Ctrl + K** nebo klikni na lupu **Rychlé hledání** v levém pruhu. Můžeš vyhledat místnosti, lidi a funkce. Hledání zpráv vychází z viditelného chatu. V soukromé konverzaci nabídne až čtyři shody z načtených zpráv tohoto kontaktu. Hledání názvů funguje i bez české diakritiky. K výběru slouží šipky, Enter a myš. Esc dialog zavře. BitWave si v paměti drží identifikátory až osmi nedávno otevřených běžných místností, dokud aplikaci nezamkneš nebo neukončíš. Dotazy neukládá na disk.

V místnosti se nejdřív zobrazí shody v naposledy načtené části chatu. Přes **Prohledat všechny zprávy** přejdeš s dotazem do dostupné lokální historie této místnosti. Při vypnutých náhledech oznámení a při sdílení celé obrazovky rychlé hledání skryje text nalezených zpráv. Stávající **Ctrl + F** otevře přímo hledání v chatu.

### Oblíbené místnosti

V místnosti otevři **Místnosti → Oblíbené**. Sbalený seznam rozbalíš ikonou bubliny nebo klávesou **/**. Na domovské obrazovce vyber **★ Oblíbené** ve filtru uložených místností.

Hvězdičkou v seznamu připni uloženou místnost. Pořadí změníš přetažením řádků na kartě **Oblíbené**. Stejné možnosti najdeš po kliknutí pravým tlačítkem na oblíbenou místnost. Přetažení řádku do složky funguje samostatně. Pořadí se ukládá lokálně s ochranou profilu a nemění historii návštěv. Najeď na řádek místnosti pro náhled stavu hovoru, sdílení, nepřečtených zpráv a dostupných členů.

## Rozložení místnosti

V seznamu **Členové** klikni levým tlačítkem na jméno nebo avatar. Na kartě uvidíš roli a stav mikrofonu. Kliknutím na krátké ID zkopíruješ celé ID profilu. Na vlastní kartě najdeš **Upravit profil**.

Pravým tlačítkem, přes **⋯** nebo klávesami **Shift+F10** otevřeš nabídku akcí. Šipkami nahoru a dolů vybereš položku, klávesou **Enter** ji potvrdíš a **Esc** nabídku zavře. Osobní akce jsou dostupné až po ověření profilu. Příteli můžeš napsat nebo zavolat, když je dostupný a máš volnou linku.

**Ztlumit u mě** vypne hlas člena jen ve tvém poslechu. **Obnovit zvuk** vrátí jeho předchozí hlasitost. V dočasné místnosti se změny po odchodu zahodí.

- **Vlevo nahoře** najdeš **Domů**, **Místnosti** a **Přátele a zprávy**. Po otevření Přátel uvidíš počty zpráv a žádostí na záložkách. **Vlevo dole** otevřeš **Stahování** ze všech místností a soukromých zpráv, **Rychlé hledání** a **Nastavení aplikace**.
- **Přidat místnost** nabídne **Mám pozvánku**, **Vytvořit místnost** a **Najít veřejnou místnost**. Domů otevře přehled a ponechá připojení na pozadí. Obnovu ze zálohy najdeš v nabídce **Správa místností**. Před obnovou opusť všechny připojené místnosti.
- **Místnosti** ukazují připojené i uložené místnosti bez duplicit. V řádku najdeš nepřečtené zprávy, hovor i sdílení. Najeď na řádek a hvězdičkou změň oblíbené. Pravým tlačítkem na řádku otevřeš nastavení a u uložených místností také oblíbené a správu složek. Pokud už máš vytvořenou složku, vyber **Přesunout do složky**. Fajfka ukazuje aktuální umístění. Místnost můžeš také přetáhnout na složku. Na Domů stejnou nabídku otevřeš i třemi tečkami a po odpojení můžeš místnost zálohovat.
- **Vpravo** se členové automaticky zobrazí od šířky 1 200 bodů. Volba **Zobrazovat** je ponechá i od šířky 1 000 bodů. Panel otevřeš přes **Členové a hovor** v záhlaví místnosti. Pod 1 000 bodů se otevře přes chat a zavře se také přes Esc nebo kliknutím mimo panel. Přes profil člena můžeš otevřít kontakt, napsat příteli nebo mu zavolat.
- **Hledat místnost** funguje i bez české diakritiky. Když zrovna nepíšeš, stiskni **/** a zadej název. Enter otevře první výsledek. Když nic nenajdeš, můžeš překlep rovnou opravit. Esc ukončí psaní a zachová dotaz. Text vymažeš křížkem. Na záložce **Vše** zrušíš filtr. Pokud byl seznam před stisknutím **/** sbalený, po zrušení hledání nebo výběru místnosti se znovu sbalí. Filtry **Oblíbené** a **Složky** zúží výběr.
- Seznam sbalíš tlačítkem v jeho záhlaví. Bublina na levé liště ho znovu otevře. V úzkém okně se seznam vysune přes chat. Zavřeš ho výběrem místnosti, kliknutím mimo seznam nebo klávesou Esc. Dokud je seznam vysunutý nebo spravuješ složky, zprávy v zakrytém chatu zůstávají nepřečtené. Ovládání hovoru ve spodní liště zůstává dostupné.
- BitWave si po restartu pamatuje ruční sbalení seznamu místností a tvoji volbu zobrazení členů. Dočasné panely v úzkém okně ani automatické přizpůsobení tyto volby nemění. Výchozí chování obnovíš v **Nastavení → Vzhled → Navigace → Seznam členů → Automaticky**.
- **Hlasový chat** má vlastní ovládání mikrofonu a poslechu. Při skrytém panelu členů nebo v jiném chatu najdeš ovládání hovoru v kompaktní liště. Připojíš se se ztlumeným mikrofonem. K hovoru v jiné místnosti se vrátíš kliknutím na jeho název.
- **V záhlaví** najdeš hledání, připnuté zprávy a soubory. Akci **Kopírovat pozvánku** najdeš podle rozložení v prázdném chatu, pod členy nebo v nabídce místnosti. Heslo předej zvlášť. Kliknutím na počet nepřečtených zpráv přejdeš k první z nich. Nabídku včetně **Opustit místnost** otevřeš třemi tečkami.
- Při sledování cizího sdílení tlačítkem s úhlopříčnými šipkami skryješ panely a chat. Opětovné kliknutí nebo Esc vrátí původní rozložení.

## Osobní nastavení místností

Klikni na název chatu a vyber **Nastavení místnosti**. Do nastavení se dostaneš i z řádku v levém panelu nebo v seznamu **Moje místnosti**. Uložené místnosti můžeš nastavit i bez připojení. U již připojené místnosti se otevře její chat. Probíhající hovor a sdílení zůstanou v původní místnosti.

- **Výchozí** přebírá aktuální nastavení aplikace. Kliknutím přepneš volbu na **Vlastní**. Dalším kliknutím vrátíš dědění. **Obnovit výchozí na této kartě** zruší jen přepisy zvolené kategorie. Změny potvrď přes **Uložit**. Při zavření křížkem nebo klávesou Esc tě BitWave před zahozením rozepsaných změn požádá o potvrzení.
- **Obrázek místnosti · Jen pro tebe** umožňuje vybrat, zkontrolovat a uložit vlastní obrázek do záhlaví i seznamu místností. Uvidíš ho jen na tomto zařízení. V dočasné místnosti vydrží jen v záhlaví do odchodu. Obrázek nemění profilovou fotku posílanou ostatním.
- **Můj vzhled** nabízí náhled barev, vzor a krytí pozadí, jas, kompaktní zprávy a omezení pohybu. Výchozí motiv nastavíš v aplikaci pod **Vzhled → Chat**.
- **Oznámení** umožní ztišit místnost na hodinu, osm hodin, den nebo trvale. Lze ponechat jen zmínky a odpovědi na vlastní zprávy dostupné v načtené části chatu. Ztišení zachová počítadlo nepřečtených zpráv. Soukromé zprávy přátel mají samostatná upozornění.
- **Hovor** upraví poslech, citlivost, potlačení šumu, ozvěny a špiček, prostorový zvuk, vyrovnání hlasitosti a Push to Talk. Volitelné automatické připojení při zahájení hovoru funguje jen v aktivním chatu s volným zvukem. Mikrofon zůstane vypnutý. Při změně režimu Push to Talk během hovoru mikrofon znovu ručně povol.
- **Zvukové pozadí** přebírá zvukové pozadí aplikace nebo nabízí vlastní stopu s hlasitostí či ticho.
- **Video** nastaví rozlišení, FPS, datový tok, režim barev, adaptivní přenos a volitelné otevření obrazu v obraze při minimalizaci. Zdroj a zvuk sdílení vybíráš znovu při každém spuštění. Automatický poslech a automatický obraz v obraze jsou ve výchozím stavu vypnuté.
- **Můj seznam** otevřeš po vstupu. Upravíš tu místní název, oblíbené, připojování a přeposílání dat. Pozvánky, heslo a stav zabezpečení najdeš pod **Přístup**.

Osobní volby se ukládají do chráněného místního souboru `rooms.ambience` podle identity místnosti. Stejné názvy se nesmíchají. Při zapomenutí místnosti se její volby odstraní. U dočasné návštěvy zůstanou pouze v paměti. Starší volby zvukového pozadí se načtou i po aktualizaci. Po zápisu nového formátu je starší verze aplikace nepřečte. Osobní volby se neposílají ostatním a nejsou součástí přenosné zálohy místnosti.

## Přátelé a soukromé hovory

Ikona dvou lidí v levé navigaci otevře **Přátele a zprávy**. Na záložce **Přátelé** vyber profil a stiskni **Napsat**. Na záložce **Zprávy** najdeš rozepsané i dřívější konverzace. Na obou záložkách můžeš hledat jména i bez diakritiky. Na domovské obrazovce můžeš kliknout přímo na jméno připojeného přítele.

1. Oba otevřete stejnou místnost v této verzi BitWave. V části **Přátelé → V této místnosti** vyber člověka a klikni na **Poslat žádost**. Kliknutím na ID zkopíruješ celý veřejný klíč. Přezdívka se může měnit nebo být v každé místnosti jiná.
2. Druhá strana vybere žádost a klikne na **Přijmout**. Pokud jste se mezitím odpojili, znovu se potkejte ve společné místnosti, aby se potvrzení doručilo. U staršího klienta bez podpory přátel žádost zůstane čekat.
3. Po potvrzení si můžete psát i po odchodu ze společné místnosti. **Volat** je dostupné u stavů Online a Pryč. Příchozí hovor vyžaduje přijetí. Mikrofon zapneš zvlášť, případně povolíš Push to Talk. Mezi místnostmi můžeš přepínat. Přímé volání, hovor v místnosti a vlastní sdílení obrazovky nelze provozovat souběžně. Uzamčení aplikace přímý hovor ukončí.

**Stav** změníš kliknutím na svůj avatar vlevo dole nebo v části **Přátelé a zprávy**. Platí pro všechny místnosti na tomto zařízení. V nabídce profilu můžeš upravit i vlastní zprávu pro přátele. Má nejvýš 100 znaků a potvrdíš ji Enterem nebo tlačítkem **Uložit**. Prázdná zpráva tu původní smaže.

**Automatický stav** přepne Online na **Pryč** po 5 minutách nečinnosti ve Windows. Jakmile začneš počítač znovu používat, vrátíš se na **Online**, i když pracuješ v jiné aplikaci. Během hovoru nebo vlastního sdílení obrazovky zůstáváš ve výchozím nastavení Online. V **Nastavení → Obecné → Automatický stav** můžeš tuto výjimku vypnout, nastavit interval 1, 5, 10, 15, 30 nebo 60 minut nebo automatiku úplně vypnout. Ručně zvolené **Pryč**, **Nerušit** a **Neviditelný** mají přednost. Automatiku znovu aktivuješ volbou **Online**, pokud je v nastavení zapnutá.

BitWave vyhodnocuje dobu nečinnosti jen na tomto počítači. Přátelům předává výsledný stav a tvoji stavovou zprávu. Při uzamčení se přímá spojení s přáteli ukončí a po odpojení tě uvidí jako **Offline**.

**Nerušit** ztiší upozornění a odmítne příchozí přímé hovory. Zprávy dál přicházejí. V nabídce profilu zvol 15 minut, 1 hodinu, 4 hodiny, do zítřka (místní půlnoc) nebo **Dokud stav nezměním**. Po uplynutí času se obnoví předchozí stav, i když mezitím BitWave restartuješ. Ruční změna stavu časovač zruší.

**Neviditelný** zobrazí přátelům Offline, skryje stavovou zprávu a potlačí indikátor psaní i příchozí přímé hovory. Spojení zůstává aktivní kvůli doručování. Ostatní ve společné místnosti tě nadále vidí, stejně jako při běžném P2P spojení mohou zjistit tvou síťovou adresu.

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
- V **Nastavení místnosti** můžeš vypnout **Po restartu obnovit připojení** a změnu uložit. Volba platí pro tuto místnost i při dalším ručním připojení. Vypnutí volby **Zapamatovat místnost na tomto zařízení** vynechá aktuální návštěvu i z obnovy. Obnovení veřejné místnosti obnoví i její nabídku v LAN a DHT.
- Při přechodu ze starší verze se převezme původní volba automatického otevření jedné místnosti. Ostatní uložené místnosti otevři jednou ručně. Neplatné přístupy BitWave přeskočí. Nedostupnost jedné místnosti nezastaví připojování ostatních.
- Seznam karet se ukládá průběžně do souboru `rooms.tabs` chráněného účtem Windows přes DPAPI. Obsahuje identifikátory a pořadí místností, výběr karty a vypnuté obnovy. Přístupy i přezdívky pocházejí z místního seznamu místností. Seznam karet není součástí přenosných záloh.

## Více připojených místností v 0.58.0

1. V otevřeném chatu klikni vlevo dole na **+ Přidat místnost** nebo na **+** ve sbaleném panelu. Můžeš otevřít uloženou místnost, přijmout pozvánku, vyhledat veřejnou místnost nebo vytvořit novou.
2. Mezi připojenými místnostmi přepínáš v levém panelu. Delší seznam posuneš kolečkem myši. Na domovské obrazovce najdeš přehled otevřených místností. Opětovné otevření stejné místnosti vybere už otevřený chat.
3. **Opustit místnost** odpojí jen vybranou místnost. Pokud v ní voláš nebo sdílíš obrazovku, BitWave si odchod nechá potvrdit. Ostatní chaty zůstanou připojené.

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
- Volba pro každou uloženou místnost zůstane i po restartu, přejmenování nebo změně hesla. BitWave ji ukládá pod účtem Windows do `rooms.ambience` v datové složce BitWave s ochranou DPAPI. Do pozvánek a přenositelných záloh se nepřidává. Při zapomenutí místnosti se volba odstraní. V místnosti bez ukládání platí jen do odchodu.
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

Pro správu přístupu aktualizujte všechny účastníky na verzi 0.83.0 nebo novější. Před převodem ulož zálohu místnosti a zvlášť zálohu identity vlastníka. Po změně neotvírej aktualizovaný profil starší verzí aplikace.

1. V uložené místnosti otevři **Nastavení místnosti → Zabezpečení a přístup**. Novou místnost s heslem spravuje identita zakladatele. Pro běžný provoz není nutná její přítomnost.
2. U nové soukromé místnosti bez hesla může ověřený vlastník použít **Přidat heslo a vyměnit pozvánku**. U starší místnosti bez ověřitelného vlastníka zvol v **Nastavení místnosti → Profil a banner** možnost **Připravit novou spravovanou místnost…**. Původní místnost zůstane připojená. Novou založ po kontrole názvu, přístupu a pravidel historie. Zprávy se mezi nimi nekopírují.
3. Vlastník vybere **Změnit heslo a zneplatnit přístupy**, dvakrát zadá novou frázi a potvrdí odpojení ostatních. Při pouhém zneplatnění pozvánek může znovu zadat dosavadní heslo. Vždy vznikne nový náhodný klíč. Pokud původní heslo někdo zná, použij jinou frázi.
4. Po opětovném otevření dej **Kopírovat pozvánku**. Nový kód `bw2-` a heslo předej odděleně pouze lidem, kteří mají mít další přístup. Předávání oprávnění dál nemůže BitWave technicky zabránit. Aktuální záloha místnosti má hodnotu uloženého přístupu.
5. Pro **Převést vlastnictví** vyber připojeného člena, porovnej s ním celý otisk a potvrď převod s novým heslem. Předej mu nový kód a heslo. Předchozí vlastník zůstává řadovým členem. Pokud má přijít i o přístup, nový vlastník po synchronizaci provede další změnu hesla. Bez podpisových klíčů vlastníka nelze vydat další platnou změnu.

### Co se stane s historií

Každá epocha používá samostatný klíč pro připojení, vyhledávání a šifrování spojení. Podepsaná změna obsahuje vazbu na předchozí epochu, identitu vlastníka, otisk přístupového klíče a kontrolní bod Merkle DAG. Autor ji podepíše kombinací Ed25519 a ML-DSA-65. Identifikátor historie, původní podpisy a vazby zpráv zůstávají stejné. Nové uzly obsahují v podepsaných datech i otisk epochy.

- Kontrolní bod potvrzuje počet událostí, otisk seřazených identifikátorů a konce větví. Klient, který seznam nemá, si ho vyžádá při navázání šifrovaného spojení. Úplná místní historie se stejným kontrolním bodem se použije znovu. Při odlišné historii vznikne oddělený archiv. Původní větev je v seznamu přístupná jako **Jen historie**. Neodeslané zprávy můžeš po novém přihlášení ručně zkopírovat a odeslat znovu. Staré události mimo kontrolní bod se automaticky nepřipojí.
- BitWave před změnou dokončí zápis archivu. Informaci o poslední přijaté epoše ukládá pod účtem Windows do složky `epochs` v datové složce BitWave. Při přerušení zápisu dokončí převod uložené místnosti při dalším spuštění. Při nedostatku místa nejdřív uvolni místo a restartuj aplikaci. Nemaž soubory profilu. Známou starší pozvánku ani starší zálohu nelze použít k přepnutí zpět. Záznam o poslední epoše zůstává i po zapomenutí místnosti.
- Oznámení o rotaci dostávají právě připojení členové spravované místnosti. Při odpojení, ztrátě oznámení, prvotní migraci nebo na čistém počítači mohou lidé se starými údaji dál otevřít původní větev. Neuvidí provoz nové epochy. Dříve stažená data nelze vzdáleně smazat. Současné změny z více kopií stejné identity mohou vytvořit konflikt. Prováděj změny na jednom zařízení.
- Pozvánka obsahuje šifrovaný řetězec změn. U migrace se před zadáním hesla zobrazí otisk prvního vlastníka. Počítej s přibližně 8 tisíci znaky na epochu a předej vždy celý kód. Tato verze podporuje nejvýše 128 epoch v řetězci a kontrolní bod pro rotaci nejvýše 16 777 216 událostí. Tyto meze omezují změnu přístupu. Zprávy se kvůli nim nemažou.

## Heslo pro soukromé místnosti

1. Vyber **Vytvořit → Soukromá** a zapni **Vyžadovat heslo**. Klikni na **Pokračovat k heslu**, zadej dvakrát stejnou frázi a vyber **Vytvořit s heslem**. Použij alespoň 12 znaků bez započtení okrajových mezer. Při zadání záleží i na mezerách.
2. Zkopíruj pozvánku `bw2-` a heslo předej jinou cestou. Příjemce s BitWave 0.54.0 nebo novějším vloží kód do **Mám pozvánku**, zadá heslo a vybere **Odemknout a připojit**. Heslo se ověří místně před připojením. Kopírování pozvánky funguje i po návratu bez hesla.
3. Po běžné návštěvě zůstane přístup uložený pod účtem Windows pomocí DPAPI. BitWave heslo místnosti neukládá. Vypnutí volby **Zapamatovat místnost na tomto zařízení** zabrání uložení nového přístupu. Již uložený přístup odebereš zapomenutím místnosti. Heslo při vstupu nezamyká místní historii.
4. **Záloha místnosti** (`.bwroom`) přenáší i odemčený přístup. Kdo získá soubor a samostatné heslo zálohy, může po obnově vstoupit bez hesla místnosti. Zálohu i přístup k účtu Windows proto chraň.

Pozvánka obsahuje náhodný klíč místnosti zašifrovaný pomocí AES-256-GCM. BitWave odvodí šifrovací klíč z hesla přes PBKDF2-HMAC-SHA256 s náhodnou solí a 600 000 iteracemi. Držitel pozvánky může zkoušet hesla offline, proto vyber dlouhou jedinečnou frázi. Uschovej si ji pro další členy. Původní heslo nelze zobrazit ani obnovit. Vlastník se zachovaným přístupem může vydat nové.

Heslo je při založení soukromé místnosti volitelné. Veřejné místnosti a původní pozvánky k nepřevedeným místnostem fungují dál. Před aktualizací si ponech zálohu profilu. Po uložení chráněné místnosti neotevírej tentýž profil ve starší verzi, která nový druh záznamu nezná.

## Vyhledávání a obsazenost v 0.52.0

V záložce **Najít místnost** můžeš hledat podle názvu i místní přezdívky místnosti. **Jen volné** vyfiltruje plné místnosti a místnosti bez odezvy. **Dle odezvy** seřadí naměřené hodnoty od nejnižší. Posun na konec seznamu požádá o další výsledky. Při filtrování můžeš použít **Hledat dál**. Hledání pracuje s načtenými záznamy.

- Katalog se při zaplnění dělí na další větve. Původní strop 96 veřejných místností odpadá.
- Otevřený seznam kontroluje viditelné veřejné místnosti přes QUIC. Protistrana může vidět tvoji IP adresu už při vyhledávání. Kontrola nepřipojuje uživatele do chatu, neodesílá přezdívku ani klíč osobní identity. **Neověřeno** znamená nabídku bez čerstvého měření. **Bez odezvy** znamená opakované neúspěšné přímé dotazy. Místnost za NAT může být stále dostupná při běžném připojení.
- Pro nové automatické vyhledávání aktualizuj klienty na 0.52.0. Verze 0.51.0 používá jiný katalog a jiné LAN nabídky. Pozvánky, místní názvy i historie zůstaly ve stejném formátu.

## Soukromé a veřejné místnosti v 0.51.0

- **Soukromá** je výchozí. Vstup vyžaduje pozvánku. Staré místnosti a pozvánky zůstávají soukromé. Dříve předané pozvánky platí dál.
- **Veřejná** vyžaduje název. Členové ji nabízejí v místní síti a přes internet v DHT. V **Najít místnost** zvol **Vstoupit**. Připojení je bez schválení do naplnění nastavené kapacity. Pro společné vyhledávání musí mít účastníci stejnou generaci katalogu.
- U veřejné místnosti počítej s tím, že se může připojit kdokoli. Při založení musíš zvolit **Jen nové zprávy** nebo **Celá historie**. Druhá možnost zpřístupní také starší zprávy a přílohy. Účastníci P2P mohou vidět tvoji IP adresu a poznat tvoji identitu podle veřejného klíče.
- Typ, veřejný název a pravidlo historie se po založení nemění. V nastavení můžeš změnit název ve svém seznamu. Pro změnu okruhu členů založ novou místnost.

## Přečtené zprávy v 0.50.0

- Každá uložená místnost si pamatuje, kam jsi dočetl. Po návratu se chat otevře u první nepřečtené zprávy. Číslo v seznamu **Místnosti**, na kartě **Najít místnost** i v levém panelu místností ukazuje počet zbývajících zpráv. Při více než 999 zprávách najeď na číslo myší.
- Počet v každé místnosti vychází z místně dostupných zpráv. Zprávy z doby nepřítomnosti přibudou po připojení a synchronizaci historie se členy místnosti. U místností bez sdílené historie se starší zprávy od ostatních nestahují.
- Přečtení se zaznamená podle poslední zobrazené zprávy v aktivním chatu nebo v místním prohlížeči historie. Zprávy doručené na pozadí zůstávají nepřečtené. Tvoje vlastní zprávy, reakce, připnutí a úpravy počet nezvyšují. Smazáním nepřečtené zprávy se počet sníží.
- Při prvním otevření po aktualizaci se původní místní historie považuje za přečtenou. BitWave ukládá pozici čtení a identifikátory nepřečtených zpráv do souboru `rooms.read` chráněného Windows DPAPI. Tyto údaje zůstávají v profilu Windows, ostatním členům se neposílají ani nejsou součástí záloh místností. Vypnutí volby **Zapamatovat místnost na tomto zařízení** uložený stav nemění. Zapomenutí místnosti ho odstraní.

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

- Vlevo otevřeš uložené místnosti, obnovu ze zálohy nebo nastavení. Centrum aktualizací otevřeš ikonou vedle nadpisu Místnosti nebo přes nastavení.
- Vpravo vyber **Vytvořit**, **Mám pozvánku** nebo **Najít místnost**. U soukromé místnosti je název volitelný a zůstává u tebe.
- Hvězdička připne místnost. V chatu můžeš přes připnuté místnosti přepínat, pokud máš připnutou i jinou místnost. U uložené místnosti otevři nabídku se třemi tečkami a vyber **Zálohovat místnost**.
- Seznam členů ukazuje účast v hovoru, ztlumení a sdílení obrazovky. Najeď na člena pro podrobnosti o jeho spojení. Štít pod názvem místnosti otevře její nastavení.
- Vpravo v poli pro zprávu najdeš obrázky a GIFy, emotikony a odeslání. Při sdílení uvidíš rozlišení, snímkovou frekvenci a datový tok. Další statistiky zobrazíš najetím na řádek pod ovládáním videa.

## Přehlednější nastavení v 0.46.1

V levém menu vyber jednu z devíti stránek. Místnost je dostupná jen po připojení. Uprav v ní jméno, obrázek nebo název ve svém seznamu a potvrď změny tlačítkem **Uložit** ve spodní liště. Rozbalením **Podrobnosti zabezpečení** zobrazíš ověření jednotlivých spojení.

V části **Zvuk** vybereš mikrofon a reproduktory, nastavíš jejich hlasitost a spustíš pětisekundový test. Úroveň potlačení ruchu a další filtry se ukládají automaticky. Technické volby najdeš v části **Síť uzlů → Pokročilé možnosti**. Dříve uložená nastavení zůstávají platná.

## Novinky v 0.46.0

### Automatické spojení přes TCP i bez UDP

1. Všichni členové před vstupem do místnosti v **Nastavení → Síť uzlů** zapnou **Povolit záložní spojení přes dobrovolný uzel**. Pole **Vlastní TCP uzly** ponechají prázdné. Volba je výchozím nastavením vypnutá a po změně se uloží. Ruční seznam má vždy přednost a BitWave jej nerozšiřuje o veřejné kontakty.
2. Otevři místnost a v **Síti uzlů** počkej, až počet veřejných TCP uzlů v pozvánce dosáhne alespoň jednoho. Potom v místnosti vyber **Kopírovat pozvánku**. Klient 0.46.0 přidá až tři právě připojené veřejné uzly včetně otisků jejich TLS klíčů. Soukromé adresy z nastavení se do pozvánky nepřidávají.
3. Kamarádovi s blokovaným UDP stačí na verzi 0.46.0 vložit tuto pozvánku a mít odchozí TCP 42541 ke společnému uzlu. Pokud lze otevřít UDP socket, přímá cesta dostane při vstupu se známým kontaktem přibližně pět sekund náskok. Pokud UDP otevřít nelze, TCP se zkusí hned.
4. V **Nastavení → Síť uzlů → Podrobnosti připojení → Topologie spojení** označuje **Auto · TCP 1** první místní spojení s automaticky nalezeným uzlem. Číslování se může mezi členy lišit. Při výpadku pomohou další společné uzly. Jeden připojený uzel sám o sobě nezaručuje dostupnost dalších členů.

**Odkud se bere první adresa** — Při dostupném UDP ji může BitWave najít přes BitTorrent Mainline DHT. Bez UDP ji vezme z pozvánky nebo z místní paměti kontaktů dané místnosti. Při založení nové ukládané místnosti může zkusit také poslední veřejné uzly z jiné místnosti. Žádný pevný centrální server se nepřidává. Na čistém profilu bez UDP a bez použitelné adresy v pozvánce nelze první uzel najít. Požádej připojeného člena o novou kopii pozvánky. Totéž platí, pokud jsou všechny kontakty nedostupné nebo uzly po restartu změnily klíč.

**Platnost a soukromí** — Kontakty v pozvánce platí sedm dní. Starší kód dál odkazuje na stejnou místnost a její historii. Rozšíření neověřuje totožnost odesílatele. Pozvánku přijímej od známého člena a předávej ji soukromě. Ověřené kontakty pro opětovné připojení chrání Windows DPAPI v souboru `tcp-relays.dpapi`. Aplikace využívá nejvýše 64 záznamů starých až sedm dní, při zápisu odstraňuje starší a při zapomenutí místnosti smaže její záznam. Dočasná návštěva tuto paměť nepoužívá. Připojení prozradí veřejnému uzlu IP adresu, dočasný identifikátor, příslušnost ke skupině na daném uzlu, čas a objem provozu. Ověřování členů a šifrování obsahu probíhá dál mezi klienty.

**Další kontakty přes TCP** — Veřejný uzel 0.46.0 nabídne na žádost až čtyři adresy ze své veřejné skupiny v DHT. Klient k tomu UDP nepotřebuje. Uzly 0.45.0 mohou dál zprostředkovávat spojení, ale další adresy nenabídnou. Klient z doporučení vyzkouší nejvýše šest různých veřejných IPv4 adres na TCP 42541 za relaci a udržuje nejvýše tři spojení současně. Kontakty zařadí do pozvánky až po úspěšné registraci. Při prvním kontaktu bez známého otisku jde o důvěru při prvním použití. Samotné doporučení nezaručuje důvěryhodnost provozovatele.

Uživatel, který chce nabídnout vlastní uzel ostatním, zvolí **Zveřejnit adresu a spustit uzel**. Volba **Spustit TCP uzel bez zveřejnění v DHT** slouží pro domluvené adresy. Takový uzel nepřijme automatickou skupinovou registraci. Samotné nezveřejnění neomezuje přístup k ručně zadané adrese.

## Ruční TCP uzly a další síťové funkce od 0.44.0

### Skupinový TCP relay a výpadek uzlu

1. Pro ručně zadané adresy stačí verze 0.44.0 nebo novější. Původní pozvánka i historie zůstávají platné. Starý režim párování 0.43 a nový skupinový režim se navzájem nevidí.
2. Na dostupném počítači otevři **Nastavení → Síť uzlů → Provoz vlastního TCP uzlu → Spustit TCP uzel bez zveřejnění v DHT**. Pro zálohu spusť další uzel na jiném počítači. Uzly potřebují příchozí TCP 42541. Spuštění je ruční. Nezveřejněná služba poslouchá na všech IPv4 rozhraních a může ji využít kdokoli, kdo se dostane na port. Pro soukromé použití omez přístup ve své síti.
3. Před vstupem do místnosti všichni povolte **Povolit záložní spojení přes dobrovolný uzel** a zadejte stejný seznam jedné až tří adres oddělených čárkou. Například `192.168.1.20:42541,192.168.1.21:42541` označuje dva uzly v LAN. Lze použít i doménu s IPv4. Při výpadku DNS zadej číselné adresy. Klientům stačí odchozí TCP ke společnému uzlu.
4. Otevři místnost nebo pozvánku. Každý člen se zaregistruje u všech zadaných uzlů i při přímém spojení, aby se mohli připojit členové bez UDP. Příchozí uživatel dá přímému spojení přibližně pět sekund náskok. Když nelze otevřít UDP socket, zkusí TCP hned. Každá dvojice má vlastní vnitřní relaci QUIC. Klient se po výpadku uzlu pokouší znovu připojit.
5. V **Nastavení → Síť uzlů → Podrobnosti připojení → Topologie spojení** vidíš cestu z tohoto počítače ke každému členovi. Číslo TCP odpovídá pořadí adres v místním seznamu. Odezva a ztráty se vztahují k vnitřnímu spojení, vnější TCP může ztráty skrýt za delší odezvu. Upload je odhad z odeslaných bajtů QUIC po odečtení hlášených ztrát za interval. Zahrnuje i další provoz BitWave a neměří volnou kapacitu celé přípojky.

Se zadanými adresami aplikace nevybírá cizí uzel mimo seznam. Pokud v síti nefunguje UDP, nefunguje ani běžné vyhledání přes LAN a DHT. Připojení TCP se aktivuje při otevření místnosti.

Zadané uzly vidí IP adresy, dočasné identifikátory spojení, příslušnost ke stejné skupině na uzlu, časy a objem provozu. Každý uzel dostává tyto údaje i při pohotovostním spojení. Provozovatel může omezit provoz. Adresa sama neověřuje provozovatele. Pozvánka a soukromé klíče se uzlu neposílají. Aplikace dál vyžaduje ověření uvnitř QUIC a šifrování obsahu. Nová vrstva nemá nezávislý audit.

### Výběr cesty a video

- U zadaných uzlů se průběžně měří odezva mezi dvojicemi přes jednotlivé uzly. Při výpadcích odpovědí nebo plných frontách dostane přednost spolehlivější cesta. Malé rozdíly nevyvolávají přepínání. Při změně uzlu se zachová vnitřní spojení, pokud je dostupná jiná cesta včas. U přeposílání přes člena se hodnotí oba úseky.
- Přímá cesta má přednost. Pokud je dlouhodobě výrazně horší než dostupný zadaný uzel, klienti si po několika měřeních mohou potvrdit přechod na TCP. Po přechodu znovu zkoušejí přímou cestu. Přechod mezi přímým spojením a TCP může krátce přerušit přenos.
- Členové si přes řídicí spojení předávají odhady odesílání a kvality cest. Hlášení jsou informativní, závisí na protistraně a po pěti sekundách se přestanou používat. Vysílající rozděluje snímky podle naměřeného přenosu, odezvy, ztrát a zahlcení u pomocníků.
- **Automatické režimy datového toku** zohledňují i čerstvé údaje od diváků, kteří přeposílají obraz. Samotné hlášení pomocníka může cíl společného enkodéru snížit jen o jeden malý krok. První odhad pro dobrovolný relay dělí 24 Mb/s mezi připojené tunely. Další měření ho mohou snížit i zvýšit podle odtoku videa a tlaku na fronty. Při dobrém příjmu potvrzeném všemi diváky se vyšší tok zkouší rychleji. Celý uzel sdílí 32 Mb/s mezi relacemi. U 4K proto preferuj přímé spojení.

### Vlastní síťové služby

V **Nastavení → Síť uzlů** lze uložit až čtyři servery STUN ve tvaru `host:port`, až osm vstupních uzlů DHT ve tvaru `IPv4:port` a povolit mapování UDP. Adresy odděl čárkou. U klienta mají přednost proměnné prostředí `BITWAVE_STUN` a `BITWAVE_DHT_BOOTSTRAP`. Vypnutí STUN zajistí hodnota `off`. Volby se ukládají při zavření nastavení. Provoz vlastního vstupního uzlu Mainline DHT na **UDP 42542** se spouští ručně a je nezávislý na TCP relay. Uzel obsluhuje také požadavky jiných uživatelů sítě Mainline. Vlastní vstupní kontakt sám o sobě neodděluje síť od veřejné DHT.

Volitelné mapování UDP je standardně vypnuté. V místnosti s DHT požádá aplikace soukromou výchozí IPv4 bránu o dočasné mapování hlavního UDP portu přes [PCP](https://www.rfc-editor.org/rfc/rfc6887.html) a při nedostupnosti zkusí [NAT-PMP](https://www.rfc-editor.org/rfc/rfc6886.html). Žádá 120 sekund, obnovuje pronájem a při běžném ukončení se pokusí mapování uvolnit. Router může nastavit jinou dobu. Mapování nezaručuje dostupnost přes další NAT. Při ručním `BITWAVE_PUBLIC_ADDR` se nespouští. Pravidla firewallu zůstávají beze změn.

## Změny v 0.42.0

**Automatické připojení je zapnuté bez dalšího nastavování.** Vytvoř místnost nebo otevři pozvánku. Pod **Nastavení → Síť uzlů** uvidíš zjištěný síťový adaptér, druh IPv4 a dostupnost IPv6. U otevřené místnosti s DHT najdeš také stav STUN, DHT a počty přímých spojení a spojení přes prostředníky.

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
- **Trvalá kompakce je experimentální a ve výchozím stavu vypnutá.** Nový formát dosud neprošel nezávislou bezpečnostní kontrolou. Před zapnutím opusť místnost a ulož si šifrovanou zálohu .bwroom. V **Nastavení → Úložiště** můžeš zapnout **Trvale komprimovat ověřené skupiny ve všech uložených místnostech**. Volba platí pro tento počítač. Každou místnost zpracuje BitWave při jejím řádném zavření. Převod velké historie může prodloužit ukončení a potřebuje volné místo na dočasnou kopii.
- **Nevratný krok** odstraní z pracovního archivu 32 původních autorských podpisů ML-DSA-65 po přechodu na společný hybridně podepsaný kořen. Pozdější vypnutí volby původní podpisy neobnoví. Zůstává možnost ověřit, že autor potvrdil obsah ve skupině. Původní individuální postkvantový podpis pak nelze samostatně předložit. Odstranění souborů nezaručuje fyzické přepsání úložiště a netýká se starých exportů ani kopií u ostatních členů.
- **Ověření jedné zprávy** používá její původní ID, individuální podpisy Ed25519 autora i zařízení, index listu, pět sousedních otisků a certifikát skupiny. Ostatních 31 zpráv příjemce nepotřebuje. Při začleňování do DAG navíc ověří závislosti a pořadí zařízení. Důkaz příslušnosti sám o sobě nedokládá úplnost historie ani čas odeslání.
- **Přenos historie a zálohy** sdílejí opakované certifikáty v rámci jedné dávky. Nové zprávy se stále podepisují jednotlivě. Člen může ověřovat i předávat kompaktní záznamy, když je jeho vlastní trvalá kompakce vypnutá. V místnosti bez sdílené historie se staré skupiny nepřenášejí. Záloha .bwroom ve formátu 4 zachová dostupný typ důkazu. Import podporuje formáty 1 až 4.
- **Nastavení → Úložiště** zobrazuje počet trvale seskupených skupin a logickou úsporu podpisů. Tlačítko **Přeměřit** načte také velikosti souborů před a po posledním úspěšném převodu. Výsledek závisí na velikosti historie a přílohách.

## Posílání souborů

V místnosti použij tlačítko **+** nebo přetáhni vybrané soubory do chatu. U přítele klikni na **Soubor** a poté na **Odeslat soubor** nebo **Odeslat vše**. Odeslání v místnosti může být i odpovědí na zprávu. Soubor lze vyhledat podle názvu nebo popisku. Název a velikost uvidí i noví členové s přístupem k historii. Do veřejné místnosti se může připojit i člověk bez pozvánky.

- **Velké soubory.** BitWave přenáší soubory po blocích o velikosti 1 MiB. U souborů nad 4 092 GiB velikost bloku automaticky zvýší až na 8 MiB, aby se seznam otisků vešel do chráněného úložiště. Současný formát tak pojme až 32 736 GiB na soubor. Příjemce potřebuje dostatek místa na disku. Pro velké soubory používejte stejnou aktuální verzi BitWave.
- **Co se sdílí.** BitWave přečte vybraný soubor na místním disku a do podepsané zprávy vloží název, velikost, náhodný identifikátor a otisky. Cestu a seznam otisků bloků uloží zašifrovaně u odesílatele. Původní soubor se nekopíruje do profilu ani do zálohy historie. Starší klienti mohou zobrazit technický text nabídky.
- **Platnost podle času.** Po přípravě souboru BitWave podepíše nabídku včetně přesného konce platnosti. Výchozí doba je 24 hodin, vybrat můžeš také 15 minut, hodinu, 7 nebo 30 dní. Příjemce vidí čas podle svého časového pásma. Úprava popisku, synchronizace historie ani pokračování po výpadku platnost neprodlouží. Jednotlivá zařízení vycházejí ze svých systémových hodin. Po vypršení se nabídka v historii označí jako neplatná a nelze ji stáhnout ani dokončit. Pokud chceš přístup obnovit, pošli soubor znovu.
- **Do přesunutí.** Jediným zdrojem je v tomto režimu původní zařízení. Odesílatel musí být v chatu připojený a mít odemčenou aplikaci. Dočasné odpojení samo nabídku neruší. Při čtení bloků a před dokončením přenosu BitWave zkontroluje cestu a identitu původního souboru. Jakmile zjistí přesun, přejmenování, smazání nebo nahrazení, nabídku ukončí i pro další pokusy o stažení. Přesun a návrat téhož souboru mezi dvěma kontrolami nemusí zaznamenat. Nabídku můžeš kdykoli ukončit ručně.
- **Sdílené soubory.** V záhlaví místnosti klikni na složku vlevo od lupy. V menším okně je vidět jen ikona. Přehled zobrazuje nabídky z historie dostupné na tomto zařízení od nejnovějších včetně nabídek po vypršení platnosti. Smazané a ručně ukončené nabídky, obrázky vložené přímo do zpráv a obsah jiných místností se nezobrazují. Přepínač **Moje** ukáže jen tvoje soubory. Procházení přes **Starší** a **Novější** nemění pozici v chatu. Tlačítkem **Stáhnout** vybereš cílovou složku a jméno souboru přímo z přehledu. Kliknutím na název přejdeš k původní zprávě, kde najdeš **Uložit jako…**.
- **Průběh stahování.** Přehled a chat ovládají stejné přenosy. Přes **Soubory → Fronta** zobrazíš jednotlivá stahování v místnosti. V chatu a soukromých zprávách přepínej mezi přenosy šipkami. Stahování pokračuje i po zavření přehledu. Rychlost a zbývající čas odhaduje BitWave z nově ověřených bloků za posledních několik sekund. Při kontrole uložených bloků nebo čekání na data ukáže místo odhadu aktuální stav.
- **Pořadí ve frontě.** V každé místnosti nebo soukromé konverzaci se stahují až tři soubory současně. Další začnou podle pořadí přidání, jakmile se uvolní místo. Fronta pojme 256 nevyřízených položek. Pozastavené přenosy a položky čekající na dostupný zdroj neblokují zahájení dalšího stahování.
- **Automatické obnovení.** BitWave ukládá pořadí, cílové cesty a stav pauzy do chráněného profilu pro danou místnost a identitu. V uložených místnostech a konverzacích obnoví frontu po restartu, jakmile se znovu otevře příslušná historie. V dočasné relaci zůstává fronta jen v paměti. Při výpadku nebo nedostupném zdroji se pokusy automaticky opakují s odstupem až jedné minuty. Tlačítkem **Obnovit** ve frontě můžeš vyžádat další pokus dřív.
- **Pozastavit a Pokračovat.** Při pauze BitWave přestane žádat o další bloky. Po obnovení znovu vyhledá zdroje. Během pauzy dál platí časový limit nabídky i ukončení sdílení autorem. Při zapnutém automatickém sdílení mohou ostatní členové dál stahovat tvoje již ověřené bloky. Ruční pauza se zachová i po restartu uložené místnosti. Tlačítkem **Zrušit** odebereš přenos z fronty. Při výslovném opuštění místnosti se její fronta vyprázdní. Pouhé přepnutí do jiného chatu stahování nepřeruší.
- **Zdroje.** BitWave u viditelných nabídek ověřuje dostupnost přes šifrovaná spojení s připojenými členy. Samotné ověření dostupnosti nestahuje obsah souborů. Započítává i vlastní zařízení, pokud nabízí alespoň jeden blok. Najetím na počet zobrazíš podrobnosti. Znak ≥ označuje nejnižší potvrzený počet, otazník znamená neúplné odpovědi bez potvrzeného zdroje. Samotné částečné kopie nemusejí stačit k dokončení. Otisky obsahu se kontrolují při přenosu. V režimu **Do přesunutí** se počítá pouze autor. Tlačítko **Obnovit** načte stránku znovu a vyžádá nové údaje.
- **Ukončit sdílení.** U vlastní aktivní nabídky klikni na tlačítko pod souborem a potvrď ukončení. V místnosti najdeš tuto volbu i v nabídce zprávy. Platí také pro režim **Do přesunutí** a starší nabídky bez časového limitu. Není třeba přesouvat ani mazat originál. Jiná nabídka stejného souboru zůstane aktivní.
- **Po ukončení** BitWave nahradí nabídku podepsanou textovou zprávou se stejným identifikátorem, názvem souboru, stavem „Sdílení ukončeno“ a původním popiskem. Reakce, připnutí i odpovědi zůstanou zachované. Starší úprava popisku z jiného zařízení nemůže nabídku znovu aktivovat.
- **Doručení změny.** Jakmile člen obdrží podepsanou změnu, jeho BitWave zastaví přenosy i poskytování bloků. V místnostech se sdílenou historií změnu předají dál i další členové. Odpojená část sítě může soubor nabízet do synchronizace nebo do konce platnosti. Než odejdeš, ponech aplikaci připojenou, aby mohla změnu rozeslat. Pro okamžité přerušení probíhajících přenosů po doručení změny používejte verzi 0.75.0 nebo novější. Ruční ukončení nesmaže uložená data u příjemců.
- **Rozsah omezení.** Časový limit i ruční ukončení platí pro nabídky souborů. Obrázky a GIFy vložené přímo do zprávy nadále patří do historie. Vypršení ani přesun nemaže stažené kopie či rozpracovaná data u příjemce. Nové nabídky vyžadují BitWave 0.74.0 nebo novější. Starší verze mohou zobrazit technický text bez tlačítka ke stažení. Staré zprávy nemají dodatečnou dobu platnosti.
- **Stahování z více zdrojů.** Po volbě **Stáhnout** nebo **Uložit jako…** hledá BitWave dostupné části jen přes šifrovaná spojení s připojenými členy této místnosti. Pro časovou nabídku může přenos pokračovat i po přesunutí originálu nebo odchodu autora, pokud jsou do konce platnosti dostupné všechny potřebné bloky od dalších členů. Klient potřebuje podepsanou nabídku v historii. Soubor ani cesty k němu nezveřejňuje v DHT. V soukromých zprávách a při volbě **Jen zprávy od připojení** zůstává jediným zdrojem autor.
- **Automatické sdílení.** Ve výchozím nastavení nabízíš členům stejné místnosti se sdílenou historií i ověřený začátek rozpracovaného souboru. Nabídky **Do přesunutí** se takto nesdílejí. BitWave si v chráněném profilu uloží vazbu mezi místností, zprávou, tvou identitou a místní cestou včetně otisků bloků. Díky tomu může poskytovat data i po opětovném připojení. Každý odesílaný blok znovu ověří. Přesunutí, smazání nebo úprava souboru může dostupnost omezit. Kopie stažené dřívější verzí BitWave sám nevyhledává.
- **Jak sdílení zastavit.** Přepínač **Nastavení → Úložiště → Sdílet stažené bloky s ostatními členy** platí pro všechny místnosti a zachová se po restartu. Při vypnutí zůstanou dostupné vlastní nabídky. Zamčení BitWave a odpojení z místnosti zastaví poskytování z daného zařízení. Po přijetí podepsaného smazání zprávy BitWave přestane její soubor nabízet. Již uložené kopie příjemcům zůstanou.
- **Když odejde autor časové nabídky.** Chybějící bloky si BitWave vyžádá od jiného dostupného člena. Přenos se dokončí, pokud dostupné zdroje poskytují všechny zbývající bloky. Jestliže všichni mají jen začátek souboru, BitWave počká na další zdroj.
- **Jak pokračovat.** Vyber místní cílovou složku na NTFS. BitWave do ní průběžně ukládá data pod jménem `.bitwave-….bwpart`. Při automatickém obnovení použije stejnou cestu. Po zrušení nebo u starších přenosů zahájených před verzí 0.78.0 vyber ručně stejnou nabídku, složku a cílový název. Aplikace překontroluje stažené bloky a pokračuje od prvního chybějícího nebo chybného bloku. Pokud už o soubor nestojíš, můžeš příslušný rozpracovaný soubor po zastavení smazat.
- **Dokončení.** Před uložením pod zvoleným názvem aplikace ověří celkovou délku a SHA-256. Nepřepíše existující soubor a nic automaticky nespouští. Rozpracovaná i hotová data v cílové složce leží mimo šifrovaný profil a automatický úklid obrázků. Stahuj jen soubory od lidí, kterým důvěřuješ.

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
2. V **Nastavení → Identita → Záloha** ulož novou šifrovanou zálohu **.bwidentity**. Záloha před verzí 0.36 neobsahuje ML-DSA-65 a nedokáže obnovit tutéž dvojici klíčů.
3. Na dalších počítačích před připojením nebo otevřením uložené historie obnov tuto novou zálohu. Při automatickém připojování je nejdřív vypni ve staré verzi. Dvě samostatné migrace téhož starého klíče vytvoří rozdílné postkvantové klíče. BitWave při neshodě odmítne propojení i přepsání klíče.
4. V **Nastavení → Identita → Kontakty a zařízení** porovnej s kontaktem celý společný bezpečnostní otisk obou klíčů přes jiný důvěryhodný kanál. Tím potvrdíš i dříve ověřený kontakt. Automatické zapamatování první platné dvojice nedokládá totožnost člověka. Při konfliktu se spojení odmítne.

### Co podpisy chrání

- BitWave vyžaduje současně Ed25519 i [ML-DSA-65 podle FIPS 204](https://csrc.nist.gov/pubs/fips/204/final). Oba podpisy pokrývají stejná data se značkou protokolu a oběma veřejnými klíči. Kombinace vychází z [principu dvojího ověřování NIST](https://csrc.nist.gov/Projects/post-quantum-cryptography/faqs). Jde o vlastní formát BitWave bez nezávislého bezpečnostního auditu.
- Identita podepisuje vazbu na konkrétní místnost, zařízení, síťový identifikátor a materiál exportovaný z aktuální relace TLS. Součástí je zvláštní podpis zařízení Ed25519. Hybridní podpisy mají i nové zprávy včetně příloh, odpovědi, úpravy, smazání, reakce, profilové záznamy, odvolání zařízení, nové uzly DAG a místní kontrolní body. Mediální pakety chrání šifrování relace. Jednotlivé snímky nebo zvukové pakety podpis ML-DSA nenesou.
- Staré podpisy, identifikátory zpráv a původní bajty uzlů se nemění. U nových uzlů se počítá identifikátor z hlavičky, obou veřejných klíčů a deterministických podpisů. Náhodnost podpisu ML-DSA tak nemění identifikátor stejné události. Ověření podpisu je povinné i u opakovaného uzlu. Nový podepsaný kontrolní bod zahrnuje dosavadní graf, seznam obsahových stránek a profilové záznamy.
- Zprávy označené **archiv Ed25519** mají původní úroveň ověření autorství. Při přenosu historie odesílatel navíc podepíše seznam otisků a délek oběma klíči. K převzetí dosud neznámého starého obsahu jiného autora musíš nejdřív ověřit otisk předávajícího kontaktu v této místnosti. Ověření znamená, že mu důvěřuješ jako zdroji staršího archivu. Oprava místního segmentu přijímá jen přesné dříve uložené identifikátory. Staré podpisy nemohou prodloužit již hybridně podepsanou větev.
- Jednotlivý podpis ML-DSA-65 zabírá 3 309 bajtů. Od verze 0.37 využívá zpráva přímo podpis svého uzlu DAG. Síť a přenosné zálohy používají soběstačné záznamy. V místním profilu se ověřené veřejné klíče sdílejí přes složku **identity-keys** v datové složce BitWave. Tuto složku uchovávej společně s archivem. Obsahuje i zapamatované veřejné klíče z návštěv bez ukládání zpráv. Soukromé klíče chrání Windows DPAPI.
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
- Aktualizace BUE2 mají vlastní vydavatelské klíče a vyžadují podpisy Ed25519 i ML-DSA-65. Stav štítu nezahrnuje vyhledávací provoz DHT, STUN, vysílání LAN ani ověření skutečné osoby za přezdívkou.

## Profilové obrázky od verze 0.33.0

- V otevřené místnosti vyber **Nastavení místnosti → Jméno a avatar → Vybrat obrázek…**, zkontroluj náhled a stiskni **Zveřejnit**. Fotku později vyměníš přes **Změnit obrázek…**. Volbou **Odebrat → Zveřejnit** vrátíš iniciálu.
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

- V otevřené místnosti zvol **Nastavení místnosti → Jméno a avatar → Moje přezdívka v této místnosti → Zveřejnit**. Nové jméno se po potvrzení ostatními klienty zobrazí všem bez odpojení. Hovor i sdílení obrazovky pokračují.
- Jméno může mít 1 až 24 znaků. Obsazené jméno nelze použít ani se změněnou velikostí písmen. Při současné volbě stejného jména mohou oba pokusy skončit odmítnutím.
- Všichni připojení členové musí mít alespoň verzi 0.31.0. Pokud některý člen změnu odmítne, neodpoví do pěti sekund nebo se během potvrzování změní spojení, zůstane původní přezdívka. Stačí pokus zopakovat po ustálení spojení.
- Při návštěvě bez ukládání se na tomto počítači nové jméno neuloží. Ostatní členové mohou uchovat vlastní kopii. Jinak se uloží pro další připojení do této místnosti včetně automatického startu. V ostatních místnostech zůstávají přezdívky stejné.

## Jedna identita od verze 0.30.0

- **Nastavení → Identita → Moje identita** zobrazí tvůj veřejný klíč. BitWave používá stejný klíč pro nové zprávy ve všech místnostech. Lidé, kteří ho porovnají, tě poznají i pod různými přezdívkami. Platí to i při návštěvě bez ukládání.
- Před přechodem na společnou identitu doporučujeme vytvořit zálohu identity. Po přechodu si ulož novou zálohu **.bwidentity** a používej ji na všech svých zařízeních. Obnov ji před prvním připojením na novém počítači. Starší verzi na stejném profilu po převodu nespouštěj.

## Trvalé místnosti od 0.29.0

- **Návrat do místnosti.** Otevři položku v seznamu **Moje místnosti**. Stačí i původní pozvánka. Se zapnutým ukládáním můžeš otevřít chat i jako jediný člen, bez zakladatele a bez přístupu k internetu. Při výpadku sítě musí Windows stále umožnit aplikaci vytvořit místní síťový socket. U starších pozvánek bez DHT a dočasných návštěv zůstává původní připojování.
- **Offline** znamená, že nemáš spojeného dalšího člena. Text, obrázky, úpravy, smazání i reakce se ukládají do místního podepsaného archivu. Při chybě zápisu aplikace zastaví další podepisování. Pokud jsi zvolil **Jen zprávy od připojení**, zprávy vytvořené o samotě zůstanou jen u tebe. Pro pozdější doručení zvol při založení **Sdílenou historii**.
- **Synchronizuji historii** se zobrazuje při přenosu změn. BitWave hledá dostupné členy stejné místnosti na LAN a přes DHT i po otevření. Oddělené skupiny se mohou propojit po obnovení dosažitelné cesty. Klienti porovnají konce větví Merkle DAG, ověří podpisy a návaznosti a sloučí změny. Při návratu k místní historii si vyžádají i nové položky mimo poslední stránku. Při prvním připojení se starší obsah dál stahuje během listování. Pro plnou funkčnost používejte všichni 0.45.0.
- **Online** označuje spojení s dalším členem. Doručení vyžaduje, aby se alespoň dvě kopie místnosti v určitém okamžiku propojily. Po vypnutí všech počítačů zůstávají kopie na disku. Pozvánka umožní obnovit spojení, sama žádné zprávy neobsahuje. Počet současně připojených členů určuje vlastník místnosti. Počet uložených místností už není omezen na deset. Zůstávají ochranné limity souborů a úložiště identity.
- **Hvězdička** připne místnost do levého panelu. Otevři **Nastavení místnosti** pro změnu místního názvu a ikony, kterou může tvořit symbol nebo až tři znaky. Přepnutím do jiné připnuté místnosti hovor ani sdílení neukončíš. Pokud sdílíš celý monitor, ostatní dál uvidí i nově otevřený chat.
- **Po restartu obnovit připojení** je pro každou připojenou místnost ve výchozím stavu zapnuté. Opuštěné místnosti se automaticky neotevřou.

### Záloha místnosti

1. Opusť místnost, v seznamu klikni na ikonu disku **Zálohovat místnost** a zvol samostatné heslo s alespoň 12 znaky. Soubor .bwroom obsahuje i soukromou pozvánku. Nikomu ho neposílej, pokud mu nechceš předat přístup.
2. Záloha obsahuje místní název, ikonu, připnutí, ověřený graf a lokálně dostupné zprávy a přílohy. Zatím nestažený obsah v ní není. Pro zachování autorství zálohuj samostatně také **Identitu**. Na novém zařízení obnov nejprve Identitu.
3. Na počítači se zdrojovou historií po uložení zvol **Kopírovat otisk**. Na druhém počítači spusť **Obnovit ze zálohy místnosti → Ověřit bez přidání…** po zadání hesla. Vyber soubor .bwroom a porovnej celý otisk i počty zpráv, událostí a trvalých skupin. Při neshodě uchovej původní profil i předchozí zálohu a zastav další převody.
4. Pro skutečný import otevři dialog znovu, zadej heslo, klikni na **Obnovit…** a vyber soubor. Obnova zkontroluje data a podpisy, nepřepíše existující místnost a nezapne automatické připojování. Před prvním podpisem po obnově vznikne nový klíč zařízení. Původní záloha může obsahovat i obsah smazaný později, chraň ji stejně jako živou historii.
5. Pokud se obnova přeruší při přesunu souborů, uvolni potřebné místo a znovu vyber stejnou zálohu. BitWave ověří její obsah a dokončí přesun. Složky s rozpracovanou historií ručně nemaž.

## Logování

V **Nastavení → Logování** jsou tři záložky.

- **Události** zobrazí jednu oblast nebo všechny oblasti společně. Pod tlačítkem **Filtry** vyber období, konkrétní den nebo spuštění. Pro každou oblast si prohlížeč pamatuje hledání a úroveň závažnosti. Živý výpis průběžně načítá nové záznamy. Kliknutím na řádek otevřeš detail. Mezi stránkami přecházíš ve spodní liště. **Kopírovat** zkopíruje výsledky ze všech stran.
- **Nastavení** ukazuje počet uložených denních souborů. Můžeš vypnout celé logování nebo jednotlivé oblasti, zvolit základní, standardní či podrobnou úroveň nebo zapnout dočasnou diagnostiku na 15, 30 nebo 60 minut. Po uplynutí času nebo restartu se použije běžná úroveň.
- **Úložiště** ukáže využití disku a denní soubory. Kliknutím na název otevřeš příslušný den. Odtud lze také otevřít složku, po potvrzení vymazat denní protokoly nebo uložit ZIP pro vybrané období a oblasti. ZIP obsahuje i verzi aplikace, typ instalace, systém a architekturu. Před sdílením zkontroluj obsah včetně časů připojení a bezpečnostních událostí.

Každý místní kalendářní den vznikne při první zaznamenané události jeden společný soubor `%LOCALAPPDATA%\BitWave\Logs\BitWave_RRRR-MM-DD.log`. Edice Microsoft Store používá `LocalState\BitWave\Logs` ve složce balíčku. Záznamy obsahují datum a čas s časovým posunem, závažnost, oblast, verzi, označení spuštění a popis události. Při dalších spuštěních téhož dne se do souboru připisuje.

Výchozí limity jsou **7 souborů, 7 kalendářních dnů včetně dneška a 5 MiB denně** (nejvýše 35 MiB). Nastavit lze 1 až 30 souborů, 1, 3, 7, 14 nebo 30 dnů a 1, 5, 10 nebo 25 MiB denně. Po dosažení denního limitu se uvolní přibližně nejstarší čtvrtina souboru. Při překročení ostatních limitů se odstraňují nejstarší soubory. Vypnutím automatického mazání podle stáří zůstává limit počtu i celkový strop 100 MiB. Kontrola probíhá při spuštění, změně dne, zápisu a změně nastavení. Snížení limitů může ihned odstranit starší záznamy.

Před změnou pravidel, která by odstranila soubory nebo zkrátila jejich obsah, zobrazí BitWave počet dotčených souborů a uvolněné místo. **Zrušit** zachová původní nastavení a historii. Pokud se dopad mezitím změní, aplikace si vyžádá nové potvrzení. Běžné denní čištění podle uložených pravidel probíhá automaticky.

Při 500 MiB volného místa nebo méně se zobrazí upozornění. Pod 100 MiB se pozastaví podrobné záznamy. Pod 25 MiB se pozastaví zápis protokolů a klient si za běhu ponechá až 100 posledních chyb v paměti. Po uvolnění místa zápis obnoví. Ukončením aplikace se neuložené chyby ztratí.

Při poškození konfigurace se použijí dostupné platné hodnoty a záložní nastavení. Na stránce **Logování → Nastavení** je můžeš zkontrolovat a uložit. Prohlížeč i export přeskakují neúplné a neznámé záznamy. Pro export vyber nový název souboru ZIP. Existující soubory se nepřepisují.

## Spuštění přenosné verze

1. Rozbal celý ZIP do nové složky včetně podsložky `current`. Spusť jednou `BitWave.exe` z hlavní složky. Při běžném startu se po vstupu do aplikace krátce zobrazí „Spouštím aplikaci…“. Další spuštění má obnovit běžící okno i z oznamovací oblasti.
2. Pokud se nic neukáže, poznamenej si čas kliknutí a po chvíli otevři přes Win + R složku `%LOCALAPPDATA%\BitWave\Logs`. V dnešním souboru vyhledej řádky oblasti Spuštění v daném čase, pokud je logování zapnuté.
3. Pokud se v danou dobu nezapsal žádný řádek, mohl se zdržet už spouštěč nebo systémová kontrola. Příčinou může být i nemožnost zápisu. Ověř úplnost rozbalení a případná upozornění v historii ochrany Windows. Bezpečnostní ochranu nech zapnutou. Časy v protokolu začínají až vstupem do hlavního programu.

## Chat, upozornění a běh na pozadí

Spouštěj **BitWave.exe**. Při aktualizaci se zachovají pozvánky, místnosti, historie, podpisové klíče a nastavení. Před přesunem přenosné verze vypni automatický start ve staré složce. V nové složce ho můžeš opět zapnout.

- **Křížek okno skryje. Zapnutý mikrofon, hovor i sdílení obrazovky zůstávají aktivní.** Pokud chceš přestat vysílat, nejdřív vypni mikrofon a ukonči sdílení. Kliknutím na ikonu BitWave u hodin se vrátíš do aplikace. Pravým tlačítkem otevřeš nabídku **Ukončit BitWave**. Pokud se ikonu nepodaří vytvořit, křížek aplikaci ukončí.
- Tvoje zprávy jsou vpravo, zprávy ostatních vlevo. Při čtení starších zpráv se k novým dostaneš tlačítkem s počtem nepřečtených zpráv. Ten se ukazuje i v titulku okna a u ikony s červenou tečkou. Po zobrazení konce chatu v aktivním okně se počítadlo vynuluje.
- Na novou zprávu, příchod a odchod člena upozorní krátký panel v aktivním okně. Na pozadí se použijí oznámení Windows s volitelným náhledem zprávy. Kliknutím na oznámení přejdeš na konec chatu. Zobrazení může omezit režim Nerušit nebo nastavení Windows.
- Při příchodu zazní stoupající dvojice tónů, při odchodu klesající. Používají výchozí zvukový výstup Windows. V nabídce ikony lze zvlášť vypnout upozornění a zvuky příchodů a odchodů. Volby z nabídky ikony se také ukládají.
- Pulzující kroužek kolem profilu reaguje na hlasitost místního mikrofonu a přijímaného hlasu během hovoru. Dlouhodobý hlasitý hluk může kroužek také rozsvítit.

## Historie místnosti, obrázky a GIFy

**Pozvánku sdílej jen s lidmi, kterým důvěřuješ.** Kdo ji má, může se připojit a předat ji dál. Ve veřejné místnosti může stejný přístup získat kdokoli i bez pozvánky. Volba historie se určuje při založení místnosti a později ji nelze změnit.

- **Sdílená historie** platí ve výchozím stavu i pro dosavadní místnosti. Nový člen získá dostupné starší zprávy a obrázky.
- **Jen zprávy od připojení** vyžaduje stejnou verzi protokolu jako sdílená historie. Aplikace neposílá staré texty ani přílohy. Změny popisků a textů odesílá jen těm, kterým v daném spojení nabídla originál. Po návratu se neobnoví zprávy z doby nepřítomnosti. Vlastní místní archiv zůstává dostupný. Podepsaná metadata grafu se synchronizují i v tomto režimu, včetně veřejných klíčů, typů událostí, otisků, vazeb a informací o smazání. Kdo už obsah získal, může ho předat dál i mimo aplikaci.

- **Smajlík** v obou chatech otevře systémový panel **Win + tečka**. Nabídka GIFů a obrázky emoji závisejí na verzi a nastavení Windows.
- Pro výřez obrazovky stiskni **Win + Shift + S**, vyber oblast a v chatu stiskni **Ctrl + V** nebo **Shift + Insert**. BitWave zobrazí náhled před odesláním. Při vložení běžného textu s formátováním zůstává přednost textu. Pokud je doprovodný text pouze adresou k obrázku, dostane přednost obrázek. Pro obrázek klikni pravým tlačítkem na pole zprávy a vyber **Vložit přílohu ze schránky**.
- Obrázek ze schránky se zpracuje v paměti. Při překročení limitu 3 MiB může BitWave použít JPEG nebo obrázek zmenšit. Průhledné obrázky zůstávají v PNG. Pro zachování původního souboru bez úprav jej můžeš poslat zabalený v ZIPu.
- V Průzkumníku zkopíruj **Ctrl + C** až 16 souborů z místního disku a vlož je v chatu. Videa a ostatní soubory se nabízejí ke stažení přes P2P po potvrzení. Pro síťový disk použij tlačítko **+**. Samotná cesta vložená jako text se jako příloha neotevře.
- Přidej PNG, JPEG, GIF, WebP nebo BMP přes **+**, **Soubor** nebo přetažením do chatu. Nad polem zprávy zkontroluj miniaturu a případně ji odeber křížkem. Přidej popisek a potvrď přes **Enter** nebo tlačítkem pro odeslání. Původní PNG, JPEG a GIF v mezích limitů se odesílají včetně případných metadat, například GPS souřadnic. U ostatních podporovaných obrázků do 64 MiB zkusí BitWave převod. Pokud se obrázek z disku nevejde ani po převodu, nabídne se jako soubor ke stažení.
- Limit vloženého obrázku je 3 MiB, maximálně 4 096 pixelů na stranu a celkem 12 megapixelů. Animace má nejvýše 180 snímků, v součtu 36 megapixelů před zmenšením a 6 megapixelů po zmenšení náhledu. Při více velkých animacích může aplikace snížit počet přehrávaných snímků. Náhledy se dekódují v paměti. Přijaté odkazy se automaticky neotvírají.
- **Od 0.28.0 uložená historie nemá hranici 128 zpráv ani 12 MiB na místnost.** Starší zprávy načteš posunem nahoru nebo tlačítkem **Starší zprávy**. Dolů lze listovat stejným způsobem nebo přes **K nejnovějším**. Jedna stránka má nejvýše 24 zpráv a 4 MiB podepsaných dat. Při listování se na opačném konci zprávy uvolňují z okna chatu. Toto okno drží nejvýše 72 položek a 12 MiB původních příloh. Dekódované náhledy mají vlastní mezipaměť až 48 MiB. Přenosy, zpracování obrázků, indexy a graf zabírají další paměť.
- **Listování přes síť je k dispozici od verze 0.28.0.** Ve sdílené místnosti se při připojení vymění otisky poslední stránky. Další obsah se vyžádá při listování od dostupných členů přes QUIC. Offline jsou k dispozici jen místně uložené zprávy. DHT historii neukládá. Když už žádný člen nemá kopii, zprávy zahozené starší verzí nelze obnovit.
- Při prvním připojení s ukládáním se starý archiv převede. Před aktualizací můžeš při vypnutém BitWave zálohovat celou datovou složku BitWave. Převedený archiv neotevírej ve starší verzi. V podsložce .posts jsou šifrované stránky indexu .list a zprávy s přílohami v souborech .body nebo .ref. Soubory .ref vyžadují odpovídající podepsaný uzel v místním grafu. Potřeba místa na disku roste s historií.
- Nad staršími zprávami je označení **historie**. Opětovné načtení uložené zprávy počet nepřečtených nezvyšuje. Najeď na jméno pro datum a veřejný podpisový klíč. Každý záznam má podpis odesílatele vázaný na místnost, čas, jméno, text i přílohu. Přezdívku a čas volí klient. Podpis nezaručuje občanskou totožnost, správnost hodin, úplnost historie ani trvalé vlastnictví přezdívky po odpojení.
- Historie je uložená samostatně pro každou místnost v `chat` v datové složce BitWave. Chrání ji [Windows DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata) pod tvým účtem. Programy spuštěné pod stejným účtem ji mohou číst. V seznamu uložených místností otevřeš místní kopii ikonou hodin i bez připojení k místnosti. Zapomenutí místnosti smaže také její místní historii. Přidání další místnosti starší záznamy nemaže.
- Vypnutí volby **Zapamatovat místnost na tomto zařízení** vynechá uložení místnosti, přezdívky a místní historie během dané návštěvy. Použije tvoji trvalou identitu a dočasný klíč zařízení. Při prvním použití se samotná identita uloží i v tomto režimu. Během návštěvy se pro obsah zpráv udržuje dočasná mezipaměť do 768 položek a 16 MiB. Další stránky ve sdílené místnosti lze znovu vyžádat od dostupných členů. Upozornění Windows mohou dál zobrazit obsah zprávy podle nastavení. Smazání místní kopie nesmaže kopie ostatních. V místnosti se sdílenou historií mohou při dalším připojení jejich klienti zprávy znovu poslat.

### GIFy z panelu Windows

V panelu **Win + tečka** vyber GIF a zkontroluj náhled. Při vložení animace ze schránky se do zprávy přidají obrazová data. Pokud panel předá jen samostatný odkaz na GIF z GIPHY, BitWave z něj získá identifikátor a při tvém vložení může načíst obrázek přes HTTPS z **media.giphy.com**. GIPHY v tom případě získá adresu IP odesílatele a identifikátor GIFu. Vyhledávání v samotném systémovém panelu zajišťuje Windows. BitWave neposílá GIPHY text chatu ani popisek. Do konverzace se GIF odešle až po tvém potvrzení. Příjemce k přehrání nepotřebuje přístup na GIPHY.

Při prvním zobrazení se GIF přehraje automaticky. Po odsunutí mimo viditelnou část chatu, přepnutí konverzace nebo minimalizaci se pozastaví. Pro pokračování klikni na **▶ Přehrát GIF**. V místnosti můžeš obrázek zvětšit kliknutím mimo tlačítko.

Mezipaměť vložených GIFů z GIPHY je vázaná na místní profil, šifrovaná a společná pro soukromý i skupinový chat. Uchovává až 16 stažených obrázků po nejvýše 3 MiB. Kopie staré alespoň 7 dní se při dalším použití vyřadí. Přes **Nastavení → Úložiště → Vymazat mezipaměť GIFů** můžeš kopie smazat bez změny historie. Vlastní snímky obrazovky a místní soubory se do této mezipaměti nepřidávají.

Staré zprávy s odkazem KLIPY zobrazují pouze typ média a případný popisek. Původní data v podepsané historii zůstávají beze změny. Aplikace se ke KLIPY nepřipojuje.

### Odpovědi, reakce a změny zpráv

- Akce se objeví při najetí na zprávu. Celou nabídku otevřeš pravým tlačítkem na bublině nebo kliknutím na čas zprávy. Vyber **Odpovědět**, případně přilož obrázek a odešli. Kliknutí na citaci posune chat na původní zprávu, pokud je v načtené části chatu. Citace přebírá aktuální text podle identifikátoru zprávy.
- Reakci z rychlé nabídky přidáš jedním kliknutím. Přes **Emoji Windows** můžeš vybrat a potvrdit další znak včetně podporovaných kombinací. Vlastní reakce jsou zvýrazněné. Kliknutím na stejnou reakci ji odebereš. Jeden klíč může použít až čtyři další emoji mimo rychlou nabídku u jedné zprávy. Uchovává se nejvýše 32 sad reakcí na zprávu.
- **Upravit** mění vlastní text nebo popisek. **Smazat** po potvrzení nahradí zprávu podepsanou informací o smazání, odstraní přílohu a reakce a skryje text v citacích. Zachované odpovědi ostatních se nemění. Označení smazání má přednost před staršími kopiemi, dokud je součástí uchovávané historie. Úplné vymazání u offline klientů, ze záloh a mimo aplikaci nelze zaručit.
- Na zprávy z verze 0.24 můžeš reagovat a odpovídat. Jejich původní soukromé klíče se neukládaly, takže je nelze upravovat ani mazat.
- Pro synchronizaci historie, příloh, reakcí a změn potřebují všichni verzi **0.40.0 nebo novější**. Uloženou historii po migraci neotevírej ve starší verzi. Reakce se slučují samostatně pro každý podpisový klíč. Opravy zpráv a stažené změny nezvyšují počet nepřečtených zpráv.

## Identita

Otevři **Nastavení → Identita**. Soukromé klíče chrání Windows DPAPI v profilu Windows. Každá místnost má vlastní historii, oprávnění k přístupu a klíč zařízení pro pořadí událostí. Pozvánky, historii a obsah jiných místností samotný veřejný klíč nezpřístupňuje.

- **Přechod na společnou identitu** zachová jako společný klíč první dosavadní klíč podle řazení místních identifikátorů místností. U prázdného profilu vznikne nový klíč. U starých profilů z verze 0.25 se převezme první načtený klíč archivu. Zbylé klíče zůstanou pro úpravy a mazání starších vlastních zpráv. Původní podpisy se nepřepisují. Reakce se dál rozlišují podle klíče. Starší klient nemusí přímou změnu zprávy podepsané původním klíčem přijmout, doporučujeme aktualizaci všech členů.
- **Moje identita** umožní veřejný klíč zkopírovat. Zapomenutí místnosti ho nezruší. Po zapomenutí jedné místnosti můžeš zvlášť odstranit její starší podpisový klíč. Trvalé odstranění celé identity vyžaduje odpojení, zapomenutí všech místností a potvrzení. Odstraní i starší klíče a kontakty. Zálohy zůstávají.
- **Důkazy** ověří oba podpisy dříve vydaného důkazu o propojení identit. V nových místnostech porovnej společný bezpečnostní otisk.
- **Kontakty a zařízení** umožňuje v otevřené místnosti ověřit společný otisk obou klíčů přes jiný důvěryhodný kanál. Ověření se váže na místnost a klíč. U známého jména s jiným klíčem se zobrazí varování. Zařízení se v grafu objeví při první podepsané akci. Odvolání jiného vlastního zařízení platí pro konkrétní klíč u klientů, kteří záznam přijali. Pokud má někdo klíč identity nebo použitelnou zálohu, může založit další zařízení. V takovém případě založ novou místnost a pozvánku předej bezpečným kanálem.
- **Záloha** ukládá oba soukromé klíče identity, starší podpisové klíče a ověřené kontakty do souboru **.bwidentity**. Zvol jedinečné heslo alespoň o 12 znacích. Uschovej ho zvlášť. Pro obnovu stačí první pole a **Obnovit ze souboru** po odpojení. Obnova přijme i zálohy z dřívějších verzí aplikace. Do existujícího profilu lze sloučit jen zálohu se stejným společným klíčem. Nově přidané místnosti dostanou nové klíče zařízení. Pozvánky, zprávy a soukromé klíče zařízení nejsou součástí zálohy. Bez původních klíčů nebo zálohy s heslem nelze získat autorství zpět. Záloha používá [ring](https://docs.rs/ring/latest/ring/aead/struct.LessSafeKey.html), AES-256-GCM a PBKDF2-HMAC-SHA256 se 600 000 iteracemi, náhodnou solí a jednorázovou hodnotou pro každý export.

### Merkle DAG

Každá místnost má vlastní graf podepsaných událostí. Záznam obsahuje otisk obsahu, klíče, čítač, předchozí záznam zařízení a odkazy na známé větve. Identita ho od verze 0.36 podepisuje Ed25519 i ML-DSA-65. Zařízení přidává podpis Ed25519. Ověřené spojení QUIC je s těmito klíči svázané podpisy. Členové si přes P2P předávají otisky konců větví a stahují chybějící části. V DHT se historie ani klíče identit nepublikují. Hlas a video zůstávají mimo graf.

V **Nastavení → Identita → Historie** porovnej po synchronizaci otisk s jiným členem. Shoda znamená stejné konce ověřených větví. Sama nedokládá dostupnost všech příloh ani úplnost historie. Podepsané zprávy a reakce se ověřují také samostatně a mohou dorazit před grafem. Starší zprávy nemusejí mít záznam v grafu. Při stejné revizi dvou úprav rozhoduje otisk podepsané zprávy. Nová revize rozpor uzavře. Podepsané smazání zabrání návratu staré kopie i po vyřazení zprávy z archivu. Při dvojím podepsání různých událostí se stejným čítačem se spojení s daným zařízením pozastaví.

### Automatická kompakce od verze 0.27.0

Pro nové i existující pozvánky pokračuje graf za původní hranici 16 384 událostí. Převod uloženého archivu proběhne při připojení. Před aktualizací si při vypnuté aplikaci můžeš zálohovat datovou složku BitWave. Záloha identity sama historii neobsahuje. Převedený archiv neotvírej ve starší aplikaci.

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

Na úvodní obrazovce je **Nastavení** vlevo dole. V místnosti ho najdeš dole vedle profilu. Stejné okno otevřeš pravým tlačítkem na ikoně u hodin přes **Nastavení BitWave**. Tlačítka v místnosti otevřou přímo příslušnou záložku.

**Nastavení místnosti** má samostatné okno. Otevřeš ho v nabídce názvu chatu, štítem pod názvem nebo v seznamu místností. V záhlaví vidíš název právě upravované místnosti. Najdeš tu svůj profil v místnosti, místní název, správu přístupu, obnovení připojení a přeposílání dat.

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
| Vzhled | Motiv aplikace, písmo, navigace, pozadí a rozestupy zpráv |

Zvuk, kvalita videa, klávesové zkratky a volba Push to Talk se ukládají do `media.json` v datové složce BitWave pod aktuálním účtem Windows. Po přetažení posuvníku se hodnota uloží při jeho uvolnění. Zapnutí mikrofonu, testovací nahrávka, konkrétní obrazovka, okno ani souhlas s přenosem zvuku aplikace se neobnovují. Změny místnosti potvrď přes **Uložit**. Provoz dobrovolného uzlu je po novém spuštění vypnutý.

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

### Jump List na hlavním panelu Windows

Po prvním spuštění této verze klikni pravým tlačítkem na ikonu BitWave na hlavním panelu. Pokud si ikonu připneš, můžeš z nabídky spustit BitWave rovnou na vybrané stránce. Když už aplikace běží, použije se její stávající okno. Uzamčenou aplikaci musíš nejdřív odemknout.

- **Připojit se pozvánkou** otevře formulář pro zadání kódu.
- **Vytvořit místnost** otevře nastavení nové místnosti. Vytvoření i připojení potvrdíš v aplikaci.
- **Přátelé a zprávy** otevře seznam přátel nebo konverzace podle poslední volby.
- **Vyhledat v BitWave** otevře stejné vyhledávání jako Ctrl + K.
- **Nastavení zvuku** otevře výběr mikrofonu, sluchátek a reproduktorů.

V nabídce jsou jen stálé příkazy. BitWave do ní neukládá jména přátel, názvy místností ani kódy pozvánek.

### Oznámení a pohyb

- V **Nastavení → Oznámení a pohyb** můžeš zvlášť zapnout nebo vypnout oznámení Windows na pozadí, odznak na hlavním panelu, upozornění na ikoně u hodin a rychlé akce v náhledu. Všechny čtyři volby jsou ve výchozím stavu zapnuté.
- Hlavní panel ukazuje počet nepřečtených zpráv až do 99, pak 99+. Při vyzvánění se dočasně zobrazí sluchátko. Podrobnější počty uvidíš po najetí na ikonu u hodin. BitWave respektuje režim Nerušit, ztlumení místnosti i volbu upozornění jen na zmínky.
- Tlačítka pod náhledem okna se mění podle stavu hovoru. Přijetí hovoru a připojení k hovoru v místnosti ponechají mikrofon vypnutý. Tlačítko sdílení otevře výběr zdroje, přenos spustíš až po potvrzení. Ovládání probíhajícího hovoru a sdílení zůstane dostupné i v jiném chatu. Při zamčení se rychlé akce skryjí.
- Během sdílení celého monitoru se v upozornění nezobrazí jméno, název místnosti ani obsah zprávy. Oznámení přímých zpráv a hovorů s přáteli jsou vždy obecná.

- Vypnutím **Ukázat odesílatele a text zprávy** nahradíš jméno i obsah nové zprávy obecným upozorněním v aplikaci i ve Windows. Obsah chatu v otevřeném okně zůstává viditelný. Příchody a odchody lze skrýt samostatně.
- Pokud vypneš zobrazování všech oznámení, počítadlo nepřečtených zpráv dál funguje. Zvuky se nastavují nezávisle. Tón při nové zprávě je ve výchozím stavu vypnutý. Když máš chat v popředí a sleduješ nejnovější zprávy, příchozí zpráva nepípne ani při zapnutém tónu.
- Posuvník **Hlasitost** mění všechny zvuky upozornění od 0 do 100 %. Tlačítka vedle přepínačů přehrají ukázky na výchozím výstupu Windows. Při 0 % jsou oznámení tichá. Hlasitost hovoru a sdílení se nemění.
- Nastavení se automaticky ukládá do `notifications.json` v datové složce BitWave. Soubor obsahuje volby oznámení, výchozího zvukového pozadí a omezení pohybu. Při poškození souboru se náhledy zpráv z bezpečnostních důvodů vypnou.
- **Spustit BitWave po přihlášení do Windows** je volitelné. Po zapnutí vznikne pod aktuálním účtem položka `BitWave` v `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. Při aktualizaci na stejném místě může zůstat původní název položky, aby Windows zachoval tvoji volbu. Po přihlášení se objeví pouze ikona u hodin. Na pozadí se obnoví všechna připojení z předchozího spuštění, pro která je obnova povolená. Mikrofon zůstane vypnutý. Okno otevřeš kliknutím na ikonu nebo běžným spuštěním aplikace. Pokud Windows spouštění blokují, zkontroluj také **Nastavení → Aplikace → Po spuštění**.
- Při přesunu přenosné verze nejprve automatické spouštění vypni a po přesunu ho znovu zapni. Odinstalátor BitWave odstraní položku, pokud patří odinstalovávané kopii.

## Připojení

1. Vyber **Vytvořit**, zadej přezdívku a případně název místnosti. Klikni na **Vytvořit místnost**.
2. Klikni na **Kopírovat pozvánku** a celý kód pošli soukromě ostatním.
3. Na druhém počítači zvol **Mám pozvánku**, vyplň jiné jméno a vlož pozvánku. Pro `bw2-` potřebuješ heslo a BitWave 0.54.0 nebo novější. Pro `bw1-` potřebuješ heslo a BitWave 0.53.0 nebo novější. U běžné pozvánky do místnosti s DHT potřebují účastníci BitWave 0.40.0 nebo novější. Každé spojení musí podporovat X25519MLKEM768. Pozvánky do místností s DHT zůstávají stejné. Starší pozvánku bez DHT lze dál otevřít ručně přes původní síť iroh, která může využít veřejný relay. Pro přechod na DHT založ novou místnost a jednou rozešli novou pozvánku.
4. Zprávu odešleš pomocí **Enter**. **Připojit se k hovoru** zapne poslech. Mikrofon se zapíná samostatně. Zvuk nastavíš přes **Nastavení → Zvuk** i přímo u ovládání hovoru.

## Zvuk hovoru

Volby se projeví během hovoru a zůstanou uložené i po restartu. Zařízení se obnovují podle identifikátoru Windows, takže se nezamění dva stejně pojmenované mikrofony. Pokud zařízení chybí, připoj ho a obnov seznam nebo výslovně vyber náhradní zařízení. Otevření nastavení mikrofon nezapíná. Při zapnutém mikrofonu ukazuje lišta jeho úroveň po zpracování.

### Zařízení a hlasitost

- V seznamech **Mikrofon** a **Výstupní zařízení** vyber konkrétní zařízení nebo výchozí zařízení Windows. Při vypnuté automatice se výchozí volba vyhodnotí při otevření zvukového proudu. Po připojení sluchátek použij **Znovu načíst zařízení** a vyber je v seznamu. Při zapnuté automatice se seznam aktualizuje sám.
- **Citlivost** upravuje hlasitost mikrofonu v rozsahu 0–200 % po potlačení ozvěny a ruchu a před omezením špiček. Základ je 100 %. Při zesílení můžeš zvýraznit šum. Pro vypnutí snímání v hovoru použij **Ztlumit**.
- **Hlasitost** řídí poslech ostatních účastníků, testovací nahrávky i zvuku sdíleného okna v rozsahu 0–100 %. Nastavení neovlivní hlasitost Windows ani zvuk vysílaný ze sdíleného okna.

### Hlasy účastníků

V **Nastavení → Zvuk → Hlasy účastníků** ovládáš vlastní poslech. Pokud je hovor v jiné otevřené místnosti, vidíš účastníky z ní. Změny neovlivní poslech ostatních ani zvuk sdíleného okna.

- **Automaticky vyrovnávat hlasitost** je ve výchozím stavu zapnuté. Každý hlas se vyrovnává zvlášť. Při pauzách se zesílení nezvyšuje.
- Posuvník u jména upravuje hlasitost po vyrovnání od 0 do 200 %. Při 0 % daného člověka neuslyšíš. **Obnovit** vrátí jeho hlasitost na 100 % a polohu doprostřed k tobě.
- Zapni **Prostorový zvuk**, vyber jméno a kliknutím nebo tažením v ploše nastav polohu. Vlevo a vpravo se mění poměr stereo kanálů, dál od tebe hlas slábne. Na mono zařízení se uplatní jen vzdálenost. Jde o stereofonní rozmístění bez simulace HRTF.
- BitWave si pamatuje změny podle otisku ověřené identity. Změna přezdívky, místnosti ani restart je nezruší. V souboru `media.json` na tomto počítači zůstane pro každého upraveného účastníka otisk a nastavení. Otisk není šifrovaný. Při vypnuté volbě **Zapamatovat místnost na tomto zařízení** zůstanou individuální změny jen po dobu návštěvy. Oba hlavní přepínače platí pro celou aplikaci.

### Jak se slyšet

Vyber vstup a výstup a klikni na **Spustit test · 5 s**. Mluv přirozeně. Po pěti sekundách se mikrofon vypne a uslyšíš svůj hlas po stejném zpracování jako v hovoru. Zkouška nezahrnuje výpadky sítě ani zvuková zařízení příjemce. Pokud jsi v hovoru mluvil, test tě ztlumí. Po zavření nastavení opět zvol **Zapnout mikrofon**, až budeš chtít mluvit s ostatními.

Testovací zvuk zůstává v paměti počítače a neposílá se členům místnosti. **Přehrát znovu** zopakuje poslední záznam. Po změně filtrů nebo citlivosti použij **Nahrát znovu**. Opuštěním záložky Zvuk, zastavením testu nebo novým nahráním předchozí záznam zahodíš.

Při zapnutém mikrofonu nebo testu BitWave vyhodnocuje signál před filtrací. Pokud upozorní na přebuzení vstupu, sniž hlasitost mikrofonu ve Windows nebo se trochu vzdal. Při nadměrném zesílení v aplikaci sniž **Citlivost**. Při velmi slabém signálu, delším digitálním tichu nebo neplatných vzorcích zkontroluj vybrané zařízení. Samotné ticho může způsobit i hardwarové ztlumení. V hovoru se kliknutím na upozornění dostaneš do nastavení zvuku.

### Filtry hlasu

- **Potlačit ozvěnu** používá jako referenci hlasy přehrávané aplikací BitWave a zvuk sdíleného okna, který posloucháš v aplikaci. Filtr se přizpůsobuje místnosti. Po zapnutí nebo přesunutí reproduktorů mu nech několik sekund. Pokud slyšíš vlastní hlas zpátky, měl by mít tuto volbu zapnutou především účastník, u kterého reproduktory hrají do mikrofonu.
- **Potlačení ruchu** začíná na středním stupni. Pro čistou řeč se sluchátky vyzkoušej mírné potlačení. Silné potlačení pomáhá u stálého hluku, může však změnit barvu hlasu. Cizí řeč a náhlé údery nemusí zcela odstranit.
- **AI · RNNoise** v části **Potlačení ruchu** spustí místní filtr přes knihovnu `nnnoiseless`. Filtr zpracuje dvě 10ms části při 48 kHz. Mikrofon i potlačení ozvěny pracují přímo při 48 kHz. K filtraci nepotřebuješ internet. Můžeš ji vyzkoušet v testu mikrofonu. Licenci najdeš v balíčku v souboru `media/nnnoiseless-COPYING.txt`.
- **Omezit hlasité špičky a lupnutí** zmírňuje jednotlivé impulzy a drží špičky mikrofonu přibližně pod −1,4 dBFS. Pokud zvuk zkresluje už při snímání, sniž vstupní citlivost ve Windows. Při souběhu několika hlasů se jejich součet omezuje i na výstupu.
- Hlas i stereo zvuk používají samostatné 20ms snímky Opusu při 48 kHz. Hlas začíná s rezervou 40 ms a při nepravidelném příchodu paketů ji může zvednout až na 100 ms. Po ustálení přenosu se cíl postupně snižuje. Při změnách zásoby přehrávač upraví rychlost hlasu nejvýše o 1 %. U zvuku aplikace se bere v úvahu i místní prodleva videa.
- FEC počítá chybějící hlasové snímky obnovené z opravné informace v následujícím paketu. PLC počítá náhrady odhadnuté dekodérem. Po dvou takových náhradách za sebou přehrávač při dalším výpadku počká na doplnění zásoby. Delší výpadky mohou být slyšet. Ukazatel přenosové rychlosti vychází z velikosti přijímaných snímků bez síťové režie.
- Starší klienti přijímají mikrofon přes mono PCM 16 kHz a zvuk okna přes stereo PCM 48 kHz. Tato kompatibilita se týká zvuku. Pro sdílení videa AV1 aktualizuj obě strany alespoň na verzi 0.91.0.
- Zpracování probíhá místně. Filtr mikrofonu nemění přenášenou stereo stopu sdílené aplikace. Zvuk jiných programů přehrávaných mimo BitWave není součástí reference. Při hlasitých reproduktorech nebo dlouhé prodlevě bezdrátového zařízení mohou pomoci sluchátka.

Zdrojové soubory použité části [SpeexDSP 1.2.1](https://downloads.xiph.org/releases/speex/speexdsp-1.2.1.tar.gz) jsou ve složce vendor/speexdsp. Cargo je překládá pomocí build.rs a staticky připojuje k aplikaci. Licenční podmínky najdeš v souboru media/SpeexDSP-LICENSE.txt v distribučním balíčku a ve vendor/speexdsp/COPYING ve zdrojích. Testy zvuku lze spustit příkazem `cargo test --release --locked audio:: -- --nocapture`. Používají syntetické signály a nepotřebují mikrofon.

## Automatické vyhledávání

V úvodním okně vyber **Najít místnost** a zadej svoje jméno. Po dobu otevření záložky BitWave hledá veřejné místnosti v LAN i DHT a ověřuje dostupnost uložených místností s DHT i přes internet. Při hledání nevstupuje do chatu ani do hovoru. Tlačítko **Obnovit** zahájí nové hledání.

### Vyhledání veřejné místnosti

**Najít místnost** kombinuje uložené místnosti, nabídky ze stejné sítě a veřejný katalog přes DHT. Stejnou místnost zobrazí jednou a přednost má čerstvá nabídka z LAN. Seznam může obsahovat různé místnosti se stejným názvem. Pokud chceš mít jistotu, kterou místnost otevíráš, získej pozvánku od známého.

- **LAN** používá IPv4 multicast na 239.255.82.32:42539/UDP s dosahem jedné sítě. Podepsaná nabídka přichází každých 800 ms. Bez obnovení ji klient skryje přibližně za čtyři sekundy. Adresu pro přímé spojení získává z příchozího paketu.
- **DHT** zveřejňuje veřejný název, identifikátor místnosti, přístup k historii, obsazenost, časové pořadí a podpis dočasného koncového bodu. Údaje umožňují vstup a kdokoli si je může uložit. Klient ignoruje nabídky staré 75 sekund a více. Jeden z připojených členů se pokouší obnovit záznam přibližně každých 24 sekund. Změny obsazenosti nebo vydávajícího člena vyvolají dřívější pokus, sousední změny se mohou sloučit. Síťová operace může trvat déle.
- **Dělení katalogu** začíná osmi stránkami. Každá obsahuje nejvýše tři samostatně podepsané nabídky a příznaky dvou podřízených větví. Po zaplnění stránky určí další bit identifikátoru místnosti, kam nová nabídka patří. Původní záznamy zůstávají na své stránce. Struktura se obnovuje po 15 minutách s krátkým překryvem období. Při zápisu se kontroluje předchozí verze stránky. Souběžné zápisy, výpadky nebo přepsání sdílených stránek mohou nabídky dočasně skrýt. Neexistuje autoritativní seznam všech místností.
- **Gossip** přenáší oběma směry při ověřování přes QUIC až tři podepsané změny na výměnu. Prohlížeče nabídek a aktivní členové veřejných místností tak předávají zprávy o dalších veřejných místnostech. Přenáší se původní podpis a čas. Mezipaměť pro předávání má 128 položek, nezávisle na velikosti katalogu. Záznamy neobsahují IP adresy. Internetové kontakty se dohledávají zvlášť. Přímé měření i výměnu změn může omezit NAT nebo blokované UDP.
- **Živá kontrola** používá oddělený protokol QUIC. Klient pracuje nejvýše se čtyřmi souběžnými dotazy na viditelné položky. Po dokončení kontroly čeká přibližně šest sekund před dalším dotazem. V této době může protistrana stejnou cestou oznámit změnu nebo odchod. Číslo v ms je doba dotazu a odpovědi po navázání spojení. Po 15 sekundách výsledek přestává být čerstvý. Poslední nabídka ještě může být vidět do vypršení platnosti.
- **Důvěra** vychází z podpisu dočasného klíče konkrétního koncového bodu. Podpis chrání obsah nabídky při předávání. Vlastnictví názvu, úplnost seznamu ani pravdivost hlášeného počtu členů nezaručuje. Konečnou kapacitu kontroluje místnost při připojení. Čas na obou zařízeních musí být synchronizovaný.
- LAN a DHT vyžadují UDP. Při nedostupnosti katalogu lze použít pozvánku. Starší možnost žádostí o vstup v LAN s potvrzovacím kódem byla odstraněna.

### Návrat přes internet

Uložené místnosti zůstávají v profilu Windows, dokud je nezapomeneš. Název a pozvánku ukládá do `rooms.dpapi` v datové složce BitWave pomocí Windows DPAPI. Historie začíná až návštěvami ve verzi 0.6.0. Místní název upravíš v **Nastavení místnosti**.

- **Otevřít** použije uloženou pozvánku. U trvalých místností s DHT můžeš začít psát i bez odpovědi jiného člena.
- Pravým tlačítkem na místnosti v levém panelu, třemi tečkami na Domů nebo v nabídce záhlaví otevřeš akce místnosti. **Smazat z tohoto zařízení…** po potvrzení místnost odpojí a odstraní uloženou pozvánku a místní historii včetně obrázků. Kopie ostatních členů i samostatné zálohy zůstanou zachované.
- U dočasné návštěvy můžeš pouze **Opustit místnost**. Vypnutí volby **Zapamatovat místnost na tomto zařízení** zabrání přidání nebo aktualizaci záznamu. Dříve uloženou položku ponechá.
- Automatická kontrola probíhá po otevření záložky a přibližně každých 25 až 43 sekund. Seznam se kontroluje po skupinách nejvýše deseti položek. U každé kontrolované místnosti s DHT kontroluje první dvě pozice v DHT. Ruční připojení vyzkouší až deset běžných pozic a dvě pro NAT. Starší pozvánky bez DHT se přes internet automaticky nekontrolují. Soukromé místnosti se ve veřejném katalogu nezobrazují.

### Vyhledávání přes DHT

Nové místnosti používají síť BitTorrent Mainline DHT a podepsané záznamy podle [BEP 44](https://www.bittorrent.org/beps/bep_0044.html). Každý člen se pokouší zveřejnit svůj šifrovaný kontakt, i u soukromé místnosti. Kontakt obsahuje identifikátor koncového bodu a jeho veřejné adresy. Klíče jsou odvozené z pozvánky. U veřejné místnosti může z údajů v katalogu klíče pro vyhledání kontaktů odvodit kdokoli. U soukromé místnosti se pozvánka ani název nezveřejňují. Do DHT se neposílá chat, zvuk ani obraz. Provozovatelé uzlů mohou vidět IP adresu tazatele, časy a opakované dotazy na stejné záznamy.

Kontakt se obnovuje přibližně po 100 sekundách a při změně adresy nebo pozice člena. BitWave odmítá záznamy starší pěti minut. Kopie v síti mohou zůstat déle. Měj na počítači správný čas. Po nalezení kontaktu si BitWave ověří živou odpověď člena přes přímé spojení QUIC. Zápis do DHT sám o sobě nezaručuje dosažitelnost. Stav zápisu zkontroluješ přes **Místnost**.

K prvnímu připojení do DHT musí být dosažitelný alespoň jeden známý uzel. Výchozí seznam veřejných uzlů Mainline můžeš nahradit proměnnou prostředí `BITWAVE_DHT_BOOTSTRAP`. Zadej jednu nebo více IPv4 adres uzlů DHT s portem, oddělených čárkou. Pro vyhledání stejného záznamu musí účastníci používat stejnou síť DHT. Při výpadku DHT mohou stávající spojení i vyhledávání v LAN pokračovat.

### UDP hole punching bez přesměrování portů

U místností s DHT je funkce zapnutá automaticky. Vytvoř místnost nebo otevři stávající pozvánku. Počkej, až se v **Nastavení místnosti → Můj seznam → Připojení a přeposílání dat** ukáže **kontakt v DHT**. Druhý účastník zvolí **Připojit**. Připojení může trvat několik desítek sekund. Při souběžném příchodu více lidí může být potřeba pokus zopakovat.

- **DHT · NAT · neověřeno** znamená, že je dostupný čerstvý šifrovaný kontakt, ale zatím nepřišla přímá odpověď. Výpis **Najít místnost** neodesílá žádosti o zpětné spojení. **Online** se zobrazí až po ověření živého člena.
- BitWave zjišťuje veřejnou IPv4 a port pomocí [STUN](https://www.rfc-editor.org/rfc/rfc8489.html). Výchozí služba [Cloudflare STUN](https://developers.cloudflare.com/realtime/turn/) na `stun.cloudflare.com:3478` vidí zdrojovou adresu, port a časy dotazů. Nedostává pozvánku, zprávy, zvuk ani obraz. Pokud první služba neodpoví, výchozí seznam zkusí také Google STUN na `stun.l.google.com:19302`, který vidí stejné síťové údaje. Kontrola se opakuje přibližně po 15 sekundách. Při vytvoření nebo připojení k místnosti s DHT se spouští i v LAN.
- Po kliknutí na připojení se může do DHT uložit další šifrovaný kontakt s adresou pro zpětný pokus. Příjemce přijímá žádost starou nejvýše 25 sekund. Při ztrátě nebo souběhu se žádost může jednou zopakovat. Obě strany odešlou krátké UDP pakety a ověří spojení přes QUIC. Zjištění portu, otevření cesty a komunikace po této cestě používají stejný UDP socket.
- Stav v nastavení oznamuje dostupnost kontaktu v DHT. Skutečné spojení s ostatními zkontroluj podle počtu připojených členů. Pro každou dvojici se hledá samostatná cesta. Přímé spojení může fungovat i za CGNAT, pokud síť zachovává stejné mapování UDP portu vůči různým cílům. U [mapování podle cíle](https://www.rfc-editor.org/rfc/rfc5128.html#section-3.3) a při blokování UDP může pokus selhat.

Pokud chceš vlastní STUN, nastav před spuštěním proměnnou prostředí `BITWAVE_STUN` ve tvaru `server:port`. Pro vypnutí použij `off`. BitWave pak dál používá běžné přímé spojení, IPv6 a LAN. V PowerShellu v adresáři s aplikací můžeš například spustit

```powershell
$env:BITWAVE_STUN = 'off'
.\BitWave.exe
```

### Když se přes internet nepřipojíš

1. Ověř, že síť dovoluje UDP. Vyhledávání v Mainline používá IPv4. Pro vlastní přenos může posloužit i přímo dosažitelná veřejná IPv6.
2. Pokud automatické propojení selže, můžeš pro běžnou přímou cestu zvolit stálý místní port. Například v PowerShellu v adresáři s aplikací spusť následující příkazy.

```powershell
$env:BITWAVE_UDP_PORT = '42540'
.\BitWave.exe
```

3. Na routeru přesměruj stejný UDP port na tento počítač a ve firewallu povol příslušný provoz BitWave. Pokud má veřejná strana jiný port nebo automaticky zjištěná adresa nesedí, nastav před spuštěním také `BITWAVE_PUBLIC_ADDR` ve tvaru `veřejná_IP:port`. U IPv6 dej adresu do hranatých závorek. Tyto proměnné nastavují běžnou přímou cestu. UDP hole punching a DHT používají každý samostatný socket.
4. Vyzkoušej připojení z jiné sítě. Za CGNAT, symetrickým NAT nebo při blokování UDP může přímé spojení selhat. U místností se třemi a více členy může pomoci společný účastník. Pro spojení dvou lidí lze před vstupem povolit dobrovolné uzly mimo místnost.

### P2P relay přes člena místnosti

Když se dva členové místnosti s DHT nedokážou spojit přímo, může jejich provoz předávat další člen. Například Tomáš a Matěj jsou každý za přísným CGNAT, ale oba se spojili s Klárou. Pokud má Klára zapnuté přeposílání, spojí se přes ni. V seznamu členů Tomáš u Matěje uvidí **Relay · Klára**.

- BitWave nejdřív zkouší přímou cestu. Přibližně pět sekund po zjištění společného prostředníka začne u chybějícího spojení zkoušet i záložní cestu. Během spojení přes prostředníka se dále pravidelně pokouší o přímé spojení. Jakmile uspěje, upřednostní ho.
- Přeposílání je v nové relaci aplikace zapnuté. Otevři **Nastavení místnosti**, změň volbu **Přeposílat data ostatních členů při výpadku přímé cesty** a vyber **Uložit**. Změna platí do ukončení aplikace. I po vypnutí můžeš pro vlastní spojení využít ostatní.
- V nastavení uvidíš množství přeposlaných dat od vstupu do místnosti. Prostředník přijímá i odesílá data. Za sekundu přepošle dohromady nejvýše 6 MB datagramů, tedy 48 Mb/s před přičtením režie sítě. Limit se týká jen pomocného přeposílání. Na pomalé síti může trpět kvalita hovoru i obrazu.
- Koncová zařízení navazují vlastní šifrované spojení QUIC. Prostředník vidí, mezi kterými členy přeposílá data, jejich objem a časy. Z přeposílaných paketů nečte obsah. Jako člen společné místnosti samozřejmě dál dostává zprávy a média určené i jemu.
- Prostředník předává data pouze mezi členy, se kterými je přímo spojený. Přes další prostředníky se cesta neřetězí. Při jeho odchodu nebo vypnutí přeposílání BitWave vyhledá jiného společného člena. Přepnutí může krátce přerušit přenos.
- U dvoučlenné místnosti není třetí člen, který by mohl přeposílat provoz. Když přímá cesta nefunguje, lze využít následující volitelnou síť.

### Jak se členové dohodnou na uzlech přes DHT

- Veřejný uzel vystavuje oddělené nabídky pro skupiny a pro starší párování. Klient pro skupiny přijímá z DHT jen číselné veřejné IPv4 na TCP 42541. Po navázání TLS si před odesláním údajů místnosti vyžádá potvrzení podpory skupin. Výchozí seznam veřejných uzlů BitWave nemá.
- Po úspěšné registraci může člen sdílet adresy a dočasné veřejné klíče uzlů v podepsaném šifrovaném záznamu místnosti. Klienti upřednostňují tyto kontakty a kontrolují shodu klíčů. Záznam přijímají nejvýše 125 sekund. Kontakt může obnovit kterýkoli člen. Restart uzlu změní klíč a může vyžadovat vypršení staré nabídky.
- Aktivní přenos při výpadku DHT může pokračovat. Hledání dalších uzlů závisí na dostupnosti DHT a ochotných provozovatelích. Pokud se nepodaří registrovat skupinový uzel a klient nemá spojení s členem, může zkusit starší párování pro dva. V přehledu se označuje **DHT · dvojice**. Stav **Uzel v DHT · neověřeno** v nabídce **Najít místnost** znamená čerstvou nabídku bez navázání živého spojení.
- Se zapnutým automatickým hledáním se klient může registrovat u více uzlů i při přímém spojení. Provozovatelé vidí síťové adresy, dočasné identifikátory a provozní metadata stejně jako u ručních uzlů. První výběr veřejného uzlu neověřuje důvěryhodnost provozovatele. Pozvánka se nezveřejňuje.

### Provoz dobrovolného uzlu

Pokud máš předem domluvenou adresu, stačí **Spustit TCP uzel bez zveřejnění v DHT**. Následující postup využij pro veřejné nabízení svého uzlu.

- Na samostatném počítači, který je dostupný z internetu přes veřejnou IPv4 a **TCP 42541**, otevři **Síť uzlů → Provoz vlastního TCP uzlu → Zveřejnit adresu a spustit uzel**. Za běžným routerem může provozovatel uzlu potřebovat přesměrování tohoto TCP portu a povolení ve firewallu. Aplikace sama pravidla firewallu nemění.
- Funkce zveřejní IP adresu a port uzlu v síti BitTorrent Mainline DHT přes [BEP 5](https://www.bittorrent.org/beps/bep_0005.html). Hláška **Oznámeno v DHT** potvrzuje zápis. Dosažitelnost z jiné sítě ověří až úspěšné připojení. Oznámení se při úspěchu obnovuje po osmi minutách.
- Panel ukazuje počet spojených dvojic a objem přeposlaných dat. Starší režim párování obslouží nejvýše dvě dvojice a osm čekajících rezervací. Skupinový režim má pro všechny místnosti dohromady až 128 míst pro klientské úlohy. Společný limit přeposílání je přibližně 32 Mb/s před přičtením režie sítě. Přenos zatěžuje příjem i odesílání a při ztrátách může mít vyšší zpoždění.
- Uzel může běžet i mimo místnost. Přes **Síť uzlů → Zastavit uzel** nebo ukončením aplikace se zastaví a ukončí aktivní cesty. Síť uzlů najdeš v nastavení aplikace vedle pozvánky. Starý záznam v DHT může ještě nějakou dobu zůstat viditelný.
- Obě strany navazují odchozí TCP spojení. Ve starším režimu přes DHT uzel spáruje dva přihlášené klienty podle jednorázové náhodné hodnoty. Neotevírá spojení na cílovou adresu zadanou klientem. Údaje pro spojení se ukládají do podepsaného šifrovaného záznamu místnosti, který aplikace přijímá nejvýše 125 sekund.
- Dobrovolný uzel vidí párovací údaje a obě IP adresy. Síť po cestě může vidět adresy, veřejný klíč uzlu, čas a objem provozu. Obě TCP spojení vyžadují TLS 1.3 s X25519MLKEM768 ještě před odesláním párovacího údaje. Ve starším režimu párování přes DHT si první klient zvolí veřejný uzel bez předchozí znalosti jeho identity. Druhý ověřuje klíč stejného uzlu podle šifrované nabídky v DHT. Při restartu uzlu se jeho klíč změní a je potřeba nová nabídka. Chat, hlas, obraz, zvuk a seznam členů cestují uvnitř dalšího spojení QUIC ověřeného mezi koncovými klienty. Uzel nedostane pozvánku ani klíč místnosti. Cizí uzel může provoz zdržet nebo zahodit. Služba nemá externí bezpečnostní audit.

## Místnost bez koordinátora

Při vytváření místnosti zadej do pole **Max. členů** počet současně připojených lidí včetně sebe. Výchozí hodnota je 128. Vlastník spravované místnosti může v **Nastavení místnosti → Kapacita místnosti** změnit počet a kliknout na **Zveřejnit**. Snížení kapacity nikoho neodpojí. Až se uvolní místo, může vstoupit další člen. Změnu si členové předávají v podepsaném nastavení. Při výpadku spojení se proto údaje mohou dočasně lišit. Pro nové nastavení a vyhledávání ve společném katalogu používejte stejnou aktuální verzi.

Každý účastník má vlastní spojení s každým dalším členem. V místnosti pro 10 lidí má každý 9 spojení a celkem existuje 45 dvojic. Počet svých spojení vidíš pod vlastním jménem. Počkej, až budou všichni propojeni. Zprávy, mikrofon a zvuk aplikace používají spojení mezi jednotlivými účastníky. Spojení může vést přímo, přes společného člena nebo přes dobrovolný uzel. Pokud některá dvojice není spojena, může se ztratit zpráva nebo zvuk mezi těmito dvěma členy.

Všichni mohou zkopírovat stejnou pozvánku. Každý člen nezávisle nabízí kontakty pro připojení k místnosti. Po odchodu zakladatele pokračují ostatní přes stávající spojení. Uloženou místnost s DHT můžeš znovu otevřít stejnou pozvánkou i po odchodu posledního člena. Uloženou historii můžeš dál číst přes ikonu hodin u místnosti. V chatu se starší položky načítají postupně. Jedna zpráva může mít až 16 384 znaků.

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
| Rozlišení | 1080p, 1440p, 2160p, 2880p, 4320p a nativní velikost podle zdroje, u menších oken automaticky | 1080p |
| Frekvence | 15, 24, 30, 45, 60 FPS | 60 FPS |
| Datový tok videa | 0,5 až 100 Mb/s po 0,5 Mb/s | 8 Mb/s |

**Okna.** Při tažení za okraj se přenos přizpůsobuje velikosti okna až do nastavené výšky. Menší okno se uměle nezvětšuje. Například při limitu 1440p se okno 1280 × 720 přenáší jako 1280 × 720. Po zvětšení zpět se použije původní limit. Změnu musí podporovat enkodér i dekodéry diváků. Pokud pro malé okno chybí společný režim AV1, zvětši ho nebo aktualizujte klienty. Během minimalizace se neposílají nové snímky. Příjemce může dál vidět poslední obraz. Sdílený zvuk se tím nevypíná.

**Monitory.** Minimum zůstává 1080p. U monitoru s výškou 1080 px je poloha posuvníku pevná.

**Rozměry přenosu.** Šířku aplikace spočítá podle poměru stran. Kvůli formátu 4:2:0 zaokrouhluje nativní liché rozměry dolů na sudé. Na širokoúhlém monitoru 3440 × 1440 tedy můžeš přenášet od 2580 × 1080 po 3440 × 1440. Vnitřní zarovnání enkodéru příjemce ořízne. Limit rozměru je 8192 px na každé straně a nejvýše 8192 × 4320 pixelů celkem. Ovladač může mít nižší limit.

Doporučený tok se mění se šířkou obrazu, výškou, FPS a barvami. Pro 3440 × 1440 při 60 FPS můžeš začít na 25 Mb/s. Posuvníky jsou nezávislé. Uprav je i během vysílání přes **Kvalita videa**. Číslo FPS označuje cíl pro pohyblivý obsah. Skutečná frekvence závisí na zdroji, grafice a síti.

V části **Barvy** vyber režim pro celou místnost. Můžeš jej změnit také během sdílení.

- **SDR 8 bitů** je výchozí režim pro běžný obsah.
- **SDR 10 bitů** používá desetibitové video BT.709. Běžné okno přehrávače zobrazuje osmibitový náhled.
- **HDR 10 bitů** přenáší jas podle ST 2084 (PQ) a barvy BT.2020. Pro skutečný HDR zdroj zapni HDR v nastavení obrazovky Windows a používej HDR obsah. Převedením běžné plochy do PQ nevzniknou nové detaily ve světlech. Při sledování přesuň BitWave na monitor s aktivním HDR a stiskni F11. Přehrávač použije samostatné okno s výstupem scRGB. Zavři jej klávesou Esc, F11 nebo dvojklikem. V chatu, náhledech a při vypnutém HDR se jas přizpůsobí SDR. Po změně režimu monitoru otevři celou obrazovku znovu.

Při spuštění, změně rozměrů, FPS, barev nebo příchodu a odchodu diváka si klienti od verze 0.18.0 ověří společné nastavení. Každý počítač se svého ovladače zeptá na podporované frekvence pro navržené rozměry a formát NV12 nebo P010. Odesílatel ověří i nástroje AV1 potřebné pro vlastní enkodér. Aplikace zkouší zvolenou výšku a nižší stupně 2160p, 1440p a 1080p podle poměru stran zdroje. U každé výšky upřednostní vybrané barvy a nejvyšší společné FPS do zadaného limitu. Při chybějící podpoře 10 bitů zkusí SDR 8 bitů. HDR lze přijímat i na SDR monitoru díky převodu jasu. V záhlaví vidíš dohodnutý režim, původní volby zůstanou v nastavení.

Klientům s AV1 bez nového vyjednávání a při chybějící odpovědi po dvou sekundách BitWave přiřadí nejvýše 1080p SDR 8 bitů při 30 FPS. Členové bez hardwarového dekodéru AV1 mohou dál psát a mluvit, obraz neuvidí. Pokud se nenajde společný režim pro diváky s AV1, sdílení se nespustí. Podpora hlášená ovladačem nezaručuje stejný výkon za každé zátěže.

HLG, dynamická HDR metadata a přenos metadat masteringového monitoru aplikace nepodporuje.

- **Kvalita** je výchozí režim. U starších nastavení se vypnutá adaptace převádí na **Manuální**. Když přenos čtyři sekundy nedosahuje orientační hranice pro daný obraz a limit, režim Kvalita nejdřív snižuje FPS k 30. **Plynulost** snižuje nejdřív rozlišení a **Vyvážený** střídá oba kroky. V režimu **Manuální** síť nemění cíl ani formát. Pravidla pro zátěž GPU, možnosti zdroje a společná podpora AV1 platí samostatně.
- Pro 60 FPS nabízí **Použít doporučení** orientačně 10 Mb/s pro 1080p, 18 Mb/s pro 2560 × 1440, 25 Mb/s pro 3440 × 1440, 36 Mb/s pro 4K SDR a 45 Mb/s pro 4K HDR. Tyto hodnoty nevyjadřují naměřenou rychlost internetu. Skutečný tok závisí na obsahu. Při přímém odesílání více příjemcům počítej i s počtem kopií obrazu.
- **Obnova formátu** v režimu Kvalita nejdřív ověřuje vyšší rozlišení a v režimu Plynulost vyšší FPS. Před návratem musí být dostatek toku pro další stupeň. Malý počet vynechaných snímků při jinak zdravé GPU frontě už sám nevrací dobu čekání na začátek.
- **Odesílání více lidem** zohledňuje dostupné ztrátové vzorky jednotlivých aktivních cest. Ztráty bez zaplněné fronty určí procentní rezervu z limitu. Tím se stejná míra ztrát neodečítá opakovaně od stále menšího cíle. Přetížený pomocník dostane menší část provozu. Při pokračujících hlášeních zkouší BitWave po menších krocích zvýšit tok až k limitu sníženému o rezervu.
- Síťový regulátor vyhodnocuje každý nový vzorek pouze jednou. Menší potíže musí trvat dvě měření, silné ztráty nebo opakované výpadky odesílání mohou snížit cíl už po jednom. Mezi kroky jsou alespoň dvě sekundy. Růst odezvy sám nestačí. Při poklesu zátěže cíl po dvou stabilních vzorcích roste. Při změně spojení přes dobrovolný uzel se odhad obnoví. Na nehybné ploše přenos nezkouší vyšší rozpočet. V přehledu výkonu najdeš důvod změny a oddělené počty vynechání na GPU a v síťových frontách.
- Když se všechny odesílací fronty současně plní, automatické režimy dočasně slučují vstupní snímky před kódováním. Manuální režim do tohoto omezení nevstupuje. Při návratu k vyššímu rozlišení může vysílač použít předchozí enkodér se shodnými rozměry, barvou a FPS. Uchová ho nejvýše 14 sekund při dostatku VRAM. Návrat vždy zahájí klíčovým snímkem.
- **Hlášený příjem** v grafu odesílatele ukazuje dolní medián rychlosti u diváků. Každý posílá pouze zdroji číslo proudu, pořadí měření, délku intervalu a počty bajtů a snímků po ověření a seřazení před dekódováním. Zpoždění mezi měřeními může posunout špičky vůči odesílání. Chybějící údaje včetně starších klientů zůstávají prázdné.
- **Živý náhled** ukazuje lokální obraz před kompresí v rozlišení do 640 × 360 při nejvýše 10 FPS. Vypneš ho tlačítkem **Skrýt náhled**. Pokud snímáš stejný monitor, na kterém máš otevřenou BitWave, může se obraz opakovat uvnitř sebe. Náhled skryj nebo sdílej jen okno.
- **Celá obrazovka** otevře video příjemci v samostatném okně. Použít můžeš i F11. Dvojklik v přehrávači vedle chatu přepíná viditelnost panelu. Okno zavřeš přes Esc, F11, dvojklik nebo v SDR tlačítkem při horním okraji.
- Kliknutím na údaj o kvalitě v záhlaví přehrávače otevřeš výkon videa. V běžném rozložení se pod ovládáním přibližně po sekundě obnovuje skutečné rozlišení, počet snímků za sekundu a datový tok komprimovaného videa bez zvuku a síťové režie. **Výstup** měří snímky předané do odesílací fronty. **Příjem** měří dekódované snímky. Frekvence displeje může být jiná. **RTT** je doba tam a zpět po síti. **Ztráty** jsou podíl ztracených odchozích paketů QUIC v měřicím intervalu. U více spojení se u každého ukazatele zobrazuje nejvyšší hodnota. Po najetí myší uvidíš i vynechané snímky a aktuální cíl nebo dekodér.
### Výkon videa v 0.71.0

V **Nastavení → Výkon videa** najdeš volby pro celé zařízení. Vztahují se i na přenos běžící v jiné místnosti. Profil a priorita se ukládají automaticky.

| Profil | Jak pracuje |
| --- | --- |
| Auto | Odhaduje aktivitu z velikosti a časování snímků AV1 a upravuje kvantizaci. |
| Desktop | Při dostatečném datovém toku upřednostňuje jemné detaily. |
| Gaming | Rychleji upraví kompresi při náročném pohybu. Pro krátkou frontu vyber také Nízkou latenci. |
| Cinema | Mění kvalitu pozvolněji. |
| Economy | Pro kvantizaci počítá se 72 % cílového toku a snižuje frekvenci náhledu. |

**Pevná kvalita** ponechá dohodnuté rozlišení a FPS. Při prioritě **Plynulost** může BitWave po čtyřech sekundách přetížení vyjednat nižší výšku obrazu. Ze 4K volí postupně 1800p, 1440p a 1080p a poté nižší FPS. Při prioritě **Rozlišení** po šesti sekundách potíží sníží požadovanou snímkovou frekvenci. Po 25 sekundách stabilního provozu se pokusí přidat jeden stupeň. Dostupné kombinace vždy závisejí na účastnících. Zvolený strop kvality zůstává uložený a přizpůsobení toku síti má vlastní přepínač.

Při snížení kvality klesne frekvence lokálního náhledu nejvýše na 4 FPS, při tlaku na VRAM na 2 FPS. U přijatého HDR videa aplikace standardně používá náhled převedený do SDR. Pro celoobrazovkový HDR výstup si vyžádá lineární texturu. Po zavření okna nebo přepnutí místnosti ji dekodér při dalším použití slotů uvolní. Pokud HDR nelze zobrazit, zůstane dostupný SDR převod.

Diagnostika ukazuje kolísání příchodu snímků, dobu ve frontě a místní čas od přijetí úplného snímku po převzetí rozhraním. Tato doba nezahrnuje internet ani odezvu displeje. Zvuk sdíleného okna reaguje na tento místní čas malými korekcemi rychlosti přehrávání do 0,5 %. Hlasový hovor má samostatnou zvukovou cestu.

Při ztrátě grafického zařízení se BitWave pokusí znovu vytvořit okno a napojit mediální modul na nový DirectX 12. Místnosti a zvukové služby zůstávají ve stejném procesu. Obnova sdílení vyžaduje stále platný původní zdroj, oprávnění vysílat a odemčenou relaci. Dvě obnovy za minutu jsou maximum. Přetrvávající selhání ovladače může vyžadovat nové spuštění.

### Jak BitWave vyhodnocuje síťové cesty

- Omezující GPU potřebuje k obnově 25 stabilních sekund, síť obvykle šest. Při potvrzeném příjmu všech diváků, volných frontách, nízkých ztrátách a dostatečném toku se síť může vrátit o stupeň výš už po čtyřech sekundách. Při měřeném zotavení cesty se snižování rozlišení odloží. Při dalším kroku se uplatní oba stropy. Úplné odpovědi o podpoře AV1 lze po dobu 60 sekund znovu použít pro ověřené kombinace rozlišení a barev, pokud se nezměnily rozměry zdroje, složení místnosti, připojení ani adaptér odesílatele.
- Pokud všechny cesty opakovaně zapisují pomalu a současně se plní fronty nebo na žádné z nich nelze podle opakovaných měření přenést poslední klíčový snímek do 250 ms, může automatický režim přednostně snížit rozlišení na ověřených 1080p i při prioritě kvality. Nabídka pro GPU musí odpovídat skutečně dohodnuté barvě a snímkové frekvenci. V přímém přenosu se dvěma diváky může jeden z nich dostávat úsporný obraz. Větší místnosti jej mohou použít jen bez dostupné cesty přes pomocníka a mimo dobrovolný relay. Úsporná varianta se přepíná na společném klíčovém snímku.
- Při poklesu automatického cíle pod polovinu nastaveného limitu a současně na nejvýše 4 Mb/s bere řízení komprese v úvahu i velikost jednotlivých klíčových snímků. Brání tak tomu, aby malé rozdílové snímky vyvolaly další nárůst objemu klíčových snímků. Doba přenosu má i nadále závislost na obsahu, stavu linek a výkonu zařízení.
- Diagnostika QUIC zobrazuje nejvyšší podíl ztracených paketů na jednotlivých cestách s provozem. Počítá i další přenosy na stejném spojení. Pro řízení datového toku videa používá BitWave mezery v ověřeném pořadí snímků. Při zaplnění fronty zastupitelného pomocníka dostanou přednost dostupné cesty. Výpadky přímých kopií a nedostupnost všech cest zůstávají důvodem pro snížení toku.
- Při méně než osmi snímcích za sekundu zůstává růst cíle opatrný. Mezi třemi a osmi FPS vyžaduje průběžný příjem u všech diváků a dokončené zápisy obrazu. Občasné opakování nehybné plochy cíl nezvyšuje. Pokud během intervalu upravíš nastavení, údaj o využití cíle se pro tento interval vynechá.
- TCP relay může v jednom zápisu TLS poslat až osm již připravených paketů. Každý se stále účtuje samostatně do společného rozpočtu. Při opožděném probuzení lze v dalším kroku využít nejvýše 16 ms nevyčerpané kapacity.
- Odhad kapacity porovnává nabídnuté video se zápisy do transportu, které místní odesílatel dokončil. Potvrzení příjmu ani volnou kapacitu přípojky takto zjistit nelze. Po třech průkazných vzorcích s nedostatečným odtokem se růst omezí. Samotný odhad může cíl snížit nejvýše o 20 % stropu. Po třech čistých vzorcích s dokončením alespoň 97 % nabídnutých bajtů může být obnova rychlejší.

### Testování výkonu

Test **Změny kvality** v 1., 3., 5., 7. a 9. sekundě od začátku měření zadá na GPU kopii vzorků syntetické scény. Každý obsahuje 576 rozptýlených a 96 dalších oblastí o rozměru 8 × 8 pixelů. Srovnání rozlišuje světlé a tmavé pixely nápisu AV1 s tahy širokými jeden a dva pixely. Jde o kontrolu kontrastu na známém vzoru. Výsledky čte až po doběhnutí časomíry. JSON uvádí zvlášť zadané cíle a skutečné počty bajtů v jednotlivých sekundách.

Pokud je dostupný lineární HDR výstup, test porovná jas ve stejných bodech textury scRGB ve formátu FP16 s předlohou před převodem do SDR. V JSON najdeš průměrnou absolutní odchylku jasu v nitech, nejvyšší jas vzorku a časové mezery mezi dekódovanými snímky při změně rozlišení. Samotný monitor se neměří.

Volba **Vybrat vlastní PNG nebo JPEG** nahradí syntetickou scénu pohybem obrázku v měřítku 1:1 s opakováním na okrajích. Limit je 4096 pixelů na stranu, 12 Mpx a 64 MiB. Test předpokládá sRGB, pro HDR obrázek linearizuje. Vyhodnotí se 576 oblastí bez kontroly testovacího písma. Obrázek zůstane místní. Výsledek neobsahuje cestu ani pixely.

Vývojářský test `hardware_av1_adaptive_mesh` běží 90 sekund. Tři místní klienti se spojí přes QUIC, odesílatel kóduje syntetické 4K SDR a oba příjemci dekódují AV1. Test střídá omezení zápisu na jednom a obou spojeních a ověří obnovu po jejich uvolnění. Zpoždění jednoho zápisu je omezeno na 250 ms. Formát se v tomto testu nemění, aby šel posoudit samotný síťový regulátor. Druhá varianta `hardware_av1_full_mesh_recovery` mění za stejné zátěže i FPS a rozlišení. Kontroluje návrat 4K60, rozměry u obou příjemců, počet dekódovaných snímků a nejdelší výpadek po zotavení.

Místní testy jsou dostupné mimo hovor a sdílení. Nech okno otevřené na stránce Výkon videa. Přepnutí záložky nebo minimalizace test zruší. Krátké scénáře zabírají přibližně 26 sekund pro oba barevné režimy. **Zátěž GPU** přidává druhý převod ve 4K. **Omezená paměť GPU** simuluje signál nedostatku paměti pouze v testovacím kodéru. **Změny kvality** kombinují dva přechody rozlišení s úpravami toku. **Výdrž 30 minut** měří 15 minut SDR a 15 minut HDR. Tlačítko **Uložit JSON** zapisuje souhrn, sekundové vzorky a stav GPU do vybraného souboru.

### Datový tok a fronty GPU

- V **Nastavení → Sdílení obrazovky** změň datový tok a během přenosu stiskni **Použít změny**. Volby místnosti mají dál přednost. Stejnou cestou mění cíl i volitelná adaptace na stav sítě. BitWave vyhodnocuje velikost komprimovaných snímků a předává FFmpegu index kvantizace v režimu CQP. Když se index změní, aplikace dokončí rozpracované snímky a otevře nový kontext enkodéru na hranici skupiny snímků. Přechod může krátce ovlivnit plynulost.
- Řízení kvality sleduje skutečný čas a velikost klíčových a navazujících snímků. Aktivita je odhad. U statické plochy dává přednost detailům, při náročném pohybu rychleji reaguje na překročení cíle. Vyšší QP znamená silnější kompresi. Jednotlivé snímky i krátké intervaly mohou cíl překročit.
- **Nastavení → Výkon videa** platí pro celé zařízení. Automatické řízení dovolí 1–4 rozpracované snímky, nízká latence 1–2, vyvážený režim 2–3 a výkon 3–4. Při pomalém zpracování se fronta zkrátí. Prodlouží se až po sérii rychlých dokončení. Rozpracované snímky doběhnou.
- Paměť ukazuje využití lokálního rozpočtu DXGI procesem BitWave. Při využití alespoň 90 % omezí BitWave frontu na jeden snímek a rychleji uvolňuje nevyužité prostředky. Při poklesu na 80 % nebo méně a krátkém ustálení se vrátí nastavený režim. Dostupnost údajů závisí na ovladači.
- Kliknutím na statistiky videa otevřeš přehled přenosu. Porovnej mezery v časových značkách zdroje, převzetí snímků a dokončení videa. Při 60 FPS vychází běžný interval na 16,67 ms. Delší interval na statické ploše může znamenat, že se obraz nezměnil. Počítadla v podrobnostech GPU zahrnují i místní testy.
- Graf uchovává posledních 60 měření v paměti od začátku aktuálního sdílení. Odhad kapacity vychází z dosaženého datového toku při dostatečném objemu videa a z podílu obsloužených bajtů jednotlivých cest za měřicí interval. Jde o orientační odhad pro video. Může jej ovlivnit jiný provoz na stejném spojení. Na statické ploše mohou údaje chybět. Graf neměří volnou kapacitu přípojky.
- Po měření se z posledního dekódovaného snímku testu vyhodnotí 576 oblastí 8 × 8 pixelů. Srovnání RGB s původní scénou uvádí průměrnou absolutní odchylku na stupnici 0 až 255 a PSNR v decibelech. Vyšší PSNR znamená menší chybu na vzorku. U HDR se porovnává náhled převedený do SDR. Výsledek se týká vybraných pixelů, neurčuje čitelnost celého videa ani věrnost jasu HDR na monitoru. Měření se ukládá i do volitelného JSON protokolu.
- **Standardní test 4K při 60 FPS** spouštěj mimo hovor a sdílení. Pro SDR 8 bitů a HDR 10 bitů měří po dvousekundovém zahřátí vždy deset sekund syntetického pohybu. Prochází GPU převodem, kódováním a dekódováním AV1. Nezachycuje plochu, mikrofon ani provoz sítě. Neověřuje fyzický monitor. Zavření stránky nebo zahájení hovoru či sdílení test zastaví.

### Cesta obrazu v aplikaci BitWave

Pro sdílení potřebuješ Windows 11 24H2 (sestavení 26100) nebo novější. Používej stejnou verzi BitWave na všech zařízeních. Vysílající potřebuje ovladač s hardwarovým kódováním AV1 přes Direct3D 12 a příjemce hardwarové dekódování AV1 přes Direct3D 12. Požadovaná kombinace rozlišení, profilu a funkcí kodeku musí být podporovaná ovladačem. Aplikace se při chybě nepřepíná na jiný kodek ani softwarové dekódování. Složku media vždy kopíruj spolu s EXE.

1. [Windows Graphics Capture](https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture) předává snímky vybraného monitoru nebo okna jako textury D3D11 ve formátu RGBA16F. Pouze na vstupu je D3D11 kopíruje na stejném GPU do sdílené textury. D3D12 otevře její handle a počká na signál synchronizačního objektu. Vrstva D3D11On12 se nepoužívá.
2. Výpočetní shader Direct3D 12 zachová poměr stran, použije plošný filtr a převede lineární scRGB na NV12 pro osm bitů nebo P010 pro deset bitů. Pro HDR používá převod primárních barev do BT.2020, přenosovou funkci PQ a omezený rozsah 4:2:0. Náhledy vznikají také na GPU.
3. [Enkodér](../../media/encode.h) předává GPU textury NV12 nebo P010 přes AVD3D12VAFrame do `av1_d3d12va` v libavcodec. FFmpeg vytváří celý komprimovaný proud AV1. Rozměry textury se zarovnávají na násobky 64 × 16, příjemce zobrazí jen původní viditelnou část.
4. [Kontrola paketu](../../media/packet.c) používá čtečku OBU z téže revize FFmpeg. Ověří počet a pořadí částí jedné přenášené jednotky. [Dekodér](../../media/decode.h) předává paket dekodéru `av1` v libavcodec a vyžaduje hardwarový výstup D3D12VA. Kontroluje skutečné rozměry, profil, typ snímku, barevné parametry a formát textury.
5. Po dokončení dekódování shader převede NV12 nebo P010 do RGBA pro egui. Pro zobrazení HDR na vyžádání vytvoří lineární texturu RGBA16F. [Samostatné okno](../../media/hdr.h) předává tento obraz přes [DXGI ve formátu scRGB](https://learn.microsoft.com/en-us/windows/win32/direct3darticles/high-dynamic-range) přímo z GPU. Po síti jde pouze komprimované video. Zvuk aplikace se přenáší samostatně jako stereo Opus 48 kHz, mikrofon jako mono Opus 48 kHz.

Příjem podporuje proud BitWave s profilem AV1 Main, 8 nebo 10 bitů, 4:2:0, BT.709 nebo BT.2020/PQ v omezeném rozsahu, s klíčovými a navazujícími snímky bez změny pořadí. Každý paket obsahuje jednu časovou jednotku s jedním snímkem. Rámec smí být v jednom OBU nebo rozdělen na hlavičku a skupiny dlaždic. Klíčové snímky obsahují i hlavičku sekvence. Při výpadku číslování kodeku, chybě dekódování nebo přeplnění přijímací fronty vyšle příjemce požadavek na nový klíčový snímek. U rámců přicházejících různými cestami nejprve nechá alespoň 45 ms na srovnání pořadí. Požadavky se slučují s odstupem 250 ms a platí jen pro aktuální vysílání. Periodické klíčové snímky přibližně po sekundě zůstávají zálohou. Libovolné soubory AV1 a vícevrstvé proudy aplikace nepřehraje.

### Paměť GPU v klidu

Od verze 0.19.1 používá rozhraní egui menší bloky grafické paměti. Video dál používá vlastní prostředky DirectX 12. Po ukončení vysílání, změně zdroje přenosu nebo odchodu vysílajícího se na straně příjemce zahodí čekající snímky a uvolní se poslední obraz i dekodér. GPU dokončí již zadanou práci před uvolněním příslušných prostředků. Pozastavený obraz během aktivního sdílení zůstane viditelný.

Při porovnávání verzí ve Správci úloh Windows sleduj vyhrazenou paměť GPU procesu BitWave.exe. Použij stejnou velikost okna, měřítko obrazovky a stejný stav místnosti. Po ukončení příjmu zavři také případnou nabídku s živými náhledy a nech měření několik sekund ustálit.

### Asynchronní přenos

Enkodér běží na samostatném pracovním vlákně s omezenou frontou. FFmpeg může čekat na dokončení práce GPU. Vstupní textury mají vlastní synchronizační objekty, aby enkodér neposouval časovou osu zachytávání. Na příjmu čeká fronta pro zobrazení na dokončení dekódování. Další paket dostane FFmpeg po dokončení převodu předchozího obrazu, aby se předešlo souběžnému přístupu ke stejné referenční textuře.

Enkodér a dekodér začínají se třemi místy ve frontě. Po překročení dvojnásobku časového rozpočtu klesne limit na dvě místa. Po 60 rychlých snímcích se zvýší o jedno až na čtyři. Při 60 FPS činí rozpočet 16,67 ms. Příjemce používá tento rozpočet i u pomalejšího zdroje. Časovač po zpoždění omezuje dohánění zameškaných snímků. Před kódováním má přednost poslední dostupný snímek. Dekodér zachovává pořadí referencí AV1. V režimu HDR přeskočí aplikace pokus o prezentaci, pokud by plná fronta DXGI zablokovala vlákno.

Doba zpracování v milisekundách zahrnuje čas od předání do kodeku po převzetí výsledku v aplikaci včetně front. Doba přenosu po síti se měří zvlášť. Údaj o obsazení počítá případy nedostupnosti prostředků GPU nebo prezentace od startu aplikace.

Velikost pracovních bufferů se řídí rozlišením, barevnou hloubkou a objemem dat. Síťová zpráva s videem má nadále strop 2 500 000 bajtů před obálkou distribuce. Pokud se snímek nevejde, aplikace zvýší kvantizaci a zkusí odeslat tentýž obraz jako nový klíčový snímek. Po dosažení limitu kvantizace vynechá příliš velký snímek a pokračuje klíčovým snímkem. Kvalita a frekvence mohou při velmi složitém obrazu přechodně klesnout.

Mezi texturami uvnitř GPU se data kopírují. Běžný přenos, zobrazení a náhledy nečtou celé nekomprimované snímky do operační paměti. Testy barev načtou jednotlivé kontrolní pixely. Metrika příjmu počítá dekódované snímky, frekvence vykreslení na displeji se může lišit.

## BitWave Update Engine

### Instalace a přechod na 0.97.0

Spusť BitWave-win-Setup.exe. Volba **Pro můj účet** nabídne registrovanou cestu nebo výchozí složku %LOCALAPPDATA%\Programs\BitWave. **Přenosná kopie** přenáší jen program. Identita a historie zůstávají pod tvým účtem Windows. Instalátor hledá přenosnou verzi vedle sebe a ve výchozí přenosné složce. Další kopii vyber tlačítkem **Změnit…**. Každý režim si do zavření okna pamatuje svoji cestu. Průvodce převezme češtinu pro české a slovenské prostředí Windows, jinak angličtinu. Jazyk i motiv lze přepnout v záhlaví. Pohyb záře respektuje nastavení animací ve Windows. Na pozadí a při minimalizaci si záře nevyžaduje další snímky.

Před instalací uvidíš jednoduché potvrzení připravenosti nebo důvod, proč nelze pokračovat. Volitelné funkce stav neblokují. **Podrobnosti → Technické informace** zobrazí stav podpisů vloženého balíčku, model výchozího adaptéru DirectX 12, maximální FPS hlášené ovladačem pro AV1 v obou směrech, stav HDR na hlavním monitoru, TPM a Windows Hello. Kontrola nepáruje zařízení. Údaj o FPS není měření výkonu při zátěži. Volitelný místní export JSON obsahuje verzi, výsledky kontrol a počty souborů. Vynechá model grafiky, uživatelská jména, cesty a identitu.

**Aktualizace** ukáže cílovou verzi a změny. Pokud aplikace běží, požádej ji o ukončení a potvrď výzvu v klientu. Verzi před 0.85.0 ukonči ručně přes ikonu v oznamovací oblasti. Instalátor nevynucuje ukončení. Po aktualizaci se klient aktivuje při dalším spuštění a platí běžná kontrola startu s možností návratu.

**Oprava** vyžaduje stejnou verzi a obsah vydání. Před zápisem porovná sedm souborů v adresáři verze, spouštěč a balíček pro opravu. Chybějící balíček u čerstvě rozbaleného ZIPu je očekávaný. Oprava ho doplní. Při chybě výměny souborů se obnovují dřívější soubory v opačném pořadí. Při neúplné obnově ponech složku se zálohou a zopakuj opravu. Tento postup řeší zachycené chyby zápisu, nezaručuje vrácení všech změn při náhlém přerušení napájení. Registrace ve Windows a volitelné zástupce se dokončují samostatně až po úspěšném zápisu souborů. Nevybrané možnosti při opravě neruší dřívější nastavení.

**Přechod z 0.68.0** vyžaduje pro všechny nové funkce také nový spouštěč. Zavři BitWave včetně tray. V instalátoru vyber stávající složku a stejný typ instalace. Nový spouštěč aktivuje aktualizaci klienta při prvním spuštění. Přechod přes samotný soubor `.bwupdate` zachová spouštěč 0.68.0. Pro doplnění nového spouštěče pak spusť instalátor a vyber opravu. U přenosné verze můžeš také rozbalit celý ZIP do nové složky. Vždy spouštěj **BitWave.exe v hlavní složce**. Přenosné jsou soubory programu, identita a historie zůstávají pod příslušným účtem Windows.

**Přechod z 0.67.0 a starších verzí** vyžaduje nový spouštěč. Zálohuj profil, vypni starý automatický start a ukonči aplikaci včetně tray. U přenosné verze použij nový ZIP v prázdné složce. U instalované verze nejprve odinstaluj starý program při zachování profilu a spusť nový instalátor. Samotný soubor `BitWave.bwupdate` pro BUE2 starý spouštěč nepřečte. Původ instalátoru nebo ZIPu ověř nezávisle, lokální sestavení nemá podpis Windows Authenticode.

### Centrum aktualizací

V **Nastavení → Aktualizace** zvol režim pro celý účet. Výchozí nastavení stáhne a ověří nabízené vydání a počká na potvrzení. Automatický režim naplánuje aktivaci na příští start. Režim upozornění přenáší jen údaje o nabídce a změny klíčů. Číslo nabízené verze je neověřené až do ověření obou podpisů. V ručním režimu si kontrolu spouštíš sám. Aktualizace klíčů zůstávají aktivní ve všech režimech.

První kontrola proběhne po startu při dostupném spojení, další po šesti hodinách, při neúspěchu se pokus opakuje dříve. Nabídky se sbírají z přímých spojení v připojených místnostech. Stahuje se celý balíček od jednoho člena. Při chybě se zkouší další nabídka. Poskytování balíčku ostatním je výchozím nastavením vypnuté. Limity jsou v MiB/s na přenos. Při zapnutém pozastavení mají hovory a sdílení přednost. Dlouhé pozastavení nebo odpojení může vyžadovat nové stažení.

1. Přetáhni `BitWave.bwupdate` do aplikace nebo v **Nastavení → Aktualizace** zvol **Vyhledat aktualizaci u členů**. Klient i spouštěč ověří oba podpisy, verzi, platformu, generaci profilu a otisk SHA-384 archivu. Instalátor ověřuje také vložený balíček.
2. Změny klíčů schvalují alespoň dva ze tří držitelů kořenových klíčů. Podepsanou historii změn lze převzít od účastníků i samostatně přetažením `BitWave.bwkeys`. Po převzetí odvolání přestanou aktualizace podepsané starým klíčem procházet kontrolou, včetně dříve stažených balíčků. Odpojený počítač se o změně dozví až po doručení. Odvolání neodinstaluje již běžící kód.
3. Po ukončení hovoru a sdílení zvol **Nainstalovat a restartovat**. Klient zkouší nejnovější dostupné vydání jako první. Každý balíček obsahuje celého klienta, takže při přechodu z 1.0.0 na kompatibilní 3.0.0 nepotřebuješ 2.0.0. Spouštěč ověří soubory a místo na disku, připraví aktualizaci, přepne složky a vyčká na potvrzení startu.
4. Pod účtem Windows zůstává v `%LOCALAPPDATA%\BitWaveUpdate` záznam o nejvyšší přijaté a instalované verzi i o generaci klíčů. Je společný pro přenosnou i instalovanou kopii se stejným základem důvěry. Odmítnut je starší balíček i změna již ověřeného obsahu stejné verze. Úplné smazání nebo vrácení stavu účtu ze zálohy tato ochrana nepokrývá.
5. Běžné aktualizace mění klienta. Samotný spouštěč se dodává s instalátorem a ZIPem. Podrobnosti najdeš v repozitáři v [návodu pro vydavatele](../../docs/BUE.md).

### Stálá cesta po aktualizaci

Spouštěj `BitWave.exe` v hlavní složce. Zástupci a automatický start míří na tento spouštěč. Síť a vykreslování obsluhuje klient v `current\BitWave.exe`. Pro pravidlo firewallu nebo profil grafického ovladače s VSync vyber právě tohoto klienta. Při výchozí instalaci je v `%LOCALAPPDATA%\Programs\BitWave\current\BitWave.exe`. BitWave sám pravidla firewallu ani nastavení ovladače nemění.

Pokud klient běží z `versions\<verze>`, spusť jednou nový instalátor ve stejném režimu a ve stejné složce. Při shodné verzi zvol opravu. Při změně cesty může Windows nebo ovladač vyžadovat nové potvrzení. Další aktualizace zachovají cestu, dokud nepřesuneš celou instalaci. Edici MSIX dál aktualizuje Microsoft Store.

V `versions` zůstává poslední funkční verze. Pokud přepnutí přeruší výpadek napájení, znovu spusť hlavní `BitWave.exe`. Stav obnoví podle `current.json`. Při návratu ke starému klientovi, který ještě vyžaduje původní rozložení, se použije jeho původní cesta.

Osobní profil zůstává v `%LOCALAPPDATA%\BitWave`. Starší nastavení se doplní při načtení. Před prvním uložením rozšířeného formátu se uloží záloha příslušného souboru, například `media.before-migration.json`. Návrat aplikace nevrací zpět historii zpráv.

### Oprava a návrat k funkční verzi

V centru aktualizací můžeš odloženou instalaci zrušit. Opravu spustíš ze stejného místa nebo příkazem `BitWave.exe --repair` po ukončení klienta. Potřebuješ ověřenou kopii aktuálního balíčku `repair.bwupdate`, kterou vytvoří instalátor nebo běžná aktualizace novým spouštěčem. Po samotném rozbalení ZIPu nebo při chybějícím balíčku použij instalátor stejného vydání ve stejném režimu. Při opravě zůstanou cizí soubory ve složce verze i osobní profil zachované.

Při aktualizaci se ověřuje generace profilu, čitelnost nastavení, přístupné úložiště, vytvoření lokálního síťového prostředí a načtení knihovny videa. Přihlášení přes Hello a připojení k internetu nejsou podmínkou potvrzení startu. Po třech po sobě jdoucích chybových ukončeních během prvních dvou minut spouštěč obnoví ověřenou zálohu. Pokud záloha chybí, zkusí nouzový start. Můžeš ho vyžádat i pomocí `BitWave.exe --safe-mode`. Při startu se vynechá automatické obnovení místností a napojení videa na grafické rozhraní. Ochrana profilu zůstává aktivní.

Spouštěč a klient rozlišují protokol enginu 1 a starší instalace. Klient přes rozhraní předává požadavek na opravu, odložení či okamžitý restart. V této verzi běží pouze vestavěný engine. Distribuce samostatných verzí enginu vyžaduje další aktualizaci spouštěče. Formát BUE2 pro klienta nadále dovoluje jen sedm původních souborů.

## Sestavení pro vývojáře

Potřebuješ Rust MSVC x64, Visual Studio Build Tools s C++, CMake a Windows SDK 10.0.26100 nebo novější, Git for Windows s Bash a PowerShell 7.2+. Pouze pro přechod ze starších instalací potřebuješ i .NET SDK a vpk 1.2.161. Knihovna libopus se sestavuje staticky v rámci Cargo. Pokud CMake není v PATH, nastav proměnnou `CMAKE` na úplnou cestu k `cmake.exe` z Visual Studia.

### Hardwarové sdílení obrazovky

V nastavení sdílení obrazovky vyber v řádku **Enkodér** možnost **Automaticky**, D3D12VA nebo enkodér aktivní grafické karty. Pro AV1 lze zvolit také CPU (8bitové SDR do 1080p při 30 FPS). VP8 a VP9 vždy používají CPU. Pokud ruční volba není dostupná, BitWave zkusí zálohu a předvolbu zachová. V nastavení místnosti v části Video lze základní volbu přepsat a tlačítkem Vrátit opět převzít.

V automatickém režimu BitWave pro AV1, H.264 a H.265 porovná D3D12VA s enkodérem aktivního grafického adaptéru (NVIDIA NVENC, AMD AMF nebo Intel Quick Sync přes oneVPL). Při prvním použití režimu měří čas zpracování stejného klíčového snímku. Volbu si po dobu běhu pamatuje podle adaptéru, kodeku, rozměrů, FPS a barev. Při tlaku na videopaměť druhý enkodér pro porovnání neotvírá. Aktuální enkodér uvidíš během sdílení. V diagnostice lze otestovat jednotlivé adaptéry na umělém obrazu.

Enkodéry používají sdílené textury na stejné GPU bez čtení pixelů procesorem. Přenos nepoužívá B-snímky. Adaptivní režim upravuje datový tok a podle potřeby omezuje FPS nebo rozlišení. Nejvyšší nabízená frekvence je 60 FPS. Pro 4K HDR je potřeba společná podpora AV1 nebo HEVC a 10bitového obrazu. H.264 přenáší 8bitové SDR.

Při chybě enkodéru klient zkusí druhou hardwarovou cestu s novým klíčovým snímkem. Když nelze použít H.264 nebo HEVC, klienti mohou znovu dohodnout AV1. Záloha na CPU pro AV1 a příjem H.264 a HEVC je omezena na SDR do výšky 1080 px a šířky 4096 px, při dohodě nejvýše 30 FPS. DirectX 12 je dál potřeba pro zachycení a vykreslení.

### Sdílení přes VP8 a VP9

V nastavení videa nebo konkrétní místnosti vyber VP8 či VP9. Oba režimy používají 8bitové SDR do výšky 1080 px a 30 FPS (šířka nejvýše 4096 px). Odesílatel kóduje obraz na CPU přes libvpx. FFmpeg dekóduje VP8 na CPU. U VP9 nejdřív ověří podporu D3D12VA na vybraném adaptéru a při neúspěšném spuštění použije CPU. Pro zachycení a zobrazení zůstává potřeba DirectX 12. Pokud někdo v místnosti kodek nepotvrdí, klienti zkusí společný režim AV1.

### Sestavení mediální knihovny

Při prvním spuštění [Build-Media.ps1](../../media/Build-Media.ps1) stáhne [sestavovací skript](../../media/Build-FFmpeg.ps1) konkrétní revizi FFmpeg, GNU Make, hlavičky NVENC a AMF a zdroje oneVPL, ověří jejich SHA-256 a sestaví libavcodec a libavutil pro sdílení obrazovky. [Build-Vpx.ps1](../../media/Build-Vpx.ps1) stáhne a ověří libvpx 1.15.2 a sestaví oba enkodéry pomocí MSBuild a NASM. Další sestavení využijí `target/ffmpeg`. Přepínač `-Rebuild` vynutí nový překlad. Při distribuci přilož také vygenerovaný archiv `BitWave-FFmpeg.zip` se zdroji, objektovými soubory a [návodem k novému sestavení](../../media/RELINK.md).

```powershell
cargo build --release --locked --bins
./media/Build-Media.ps1 -Destination target/release/media -TestParser
./media/Verify-Kit.ps1 -Media target/release/media/BitWave.Media.dll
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

Příkaz `./tools/Video-Fixture.ps1 -DeviceLoss` spustí test výměny zařízení ve vlastním profilu. Dva místní klienti sdílejí jen testovací okno. Test za běhu vyvolá ztrátu zařízení DirectX 12 uvnitř procesu a po obnově čeká na nové snímky 4K HDR od stejného účastníka. Systémový ovladač ostatních programů zůstane spuštěný. Testy ztráty zařízení spouštěj jednotlivě v samostatných procesech.

Samostatný příkaz `cargo test --release --locked hardware_av1_endurance_30min -- --ignored --nocapture` měří 15 minut SDR a 15 minut HDR. Pro export z testovací binárky nastav proměnnou `BITWAVE_TEST_REPORT` na úplnou cestu k souboru JSON v existující složce. V průběhu bude první dílčí výsledek nahrazen výsledkem obou režimů.

Test hardware_av1_async_ring zaplní obě fronty čtyřmi snímky 4K HDR, ověří pořadí výstupu a ukončí přenos s nedokončenými úlohami. Test hardware_av1_large_keyframe_retry ověřuje opakované kódování šumu ve 4K. Test hardware_av1_repair_over_mesh úmyslně vynechá snímek mezi dvěma klienty a ověřuje obnovení obrazu.

Testy přenosu videa včetně síťových testů potřebují kompatibilní grafiku a sestavený modul. Základní testy nesnímají plochu ani mikrofon. Integrační test živého okna ověřuje PID vlastního animovaného okna. S parametrem -Uhd po zahřátí měří 30 sekund 3840 × 2160 a následně přepne na 2560 × 1440. Bez parametru ověřuje i zvuk aplikace a náhledy v režimu 1080p.

Příkaz `./tools/Video-Fixture.ps1 -Hdr -Strict60` používá v testovacím okně vlastní přesný časovač, aby animace dodávala dostatek změn. Časování aplikace je stejné v obou režimech. Po zahřátí test vyžaduje za 30 sekund alespoň 1 799 nových snímků na vstupu enkodéru a stejný minimální počet při předání rozhraní příjemce. V každé sekundě musí být alespoň 59 snímků. Mezi snímky povoluje nejvýše 25 ms a pro 99 % rozestupů nejvýše 20 ms. Opakování obrazu v pohybující se scéně test odmítne. Pro diagnostiku bez těchto výkonnostních podmínek použij `./tools/Video-Fixture.ps1 -Hdr`. Ve výsledcích označuje `WGC` vstupy od Windows, `fresh` nové snímky přijaté enkodérem a `published` předání dekódovaného obrazu rozhraní. Skutečnou obnovovací frekvenci monitoru tento test neměří.

## Nové vydání

Pro samostatnou edici MSIX použij [postup pro Microsoft Store a zkušební balíček](../../docs/MSIX.md). Následující postup platí pro vlastní instalátor a ZIP.

Po sestavení klienta, spouštěče, nástroje vydavatele a knihovny videa postupuj podle [správy vydavatelských klíčů](../../docs/BUE.md). Vydání vyžaduje aktuální veřejný soubor `.bwkeys` a soukromý klíč vydavatele chráněný Windows DPAPI. Klíče pro podepisování nikdy nepřibaluj k aplikaci.

```powershell
./tools/Publish.ps1 -Target ./target -Releases ./Releases/0.97.0 -PrivateKey "$keys/publisher.dpapi" -KeyPolicy "$keys/1.bwkeys"
cargo test --release --no-run --locked
./tools/Verify-Release.ps1 -Release ./Releases/0.97.0 -Previous ./Releases/0.96.5 -TestBinary './target/release/deps/bitwave-<hash>.exe' -EngineTestBinary './target/release/deps/bitwave_engine-<hash>.exe' -Target ./target
```

Doplň adresář klíčů `$keys`, platnou generaci a skutečnou cestu k testovacímu programu klienta. Parametr `-Previous` lze použít od druhého vydání formátu BUE2. Volitelné přepínače `-LegacyBridge -LegacyPrivateKey <cesta> -Vpk ./.tools/vpk.exe` slouží pouze pro samostatný přechodový balíček Velopacku. Starý veřejný klíč `src/publisher.bin` patří tomuto přechodu.
