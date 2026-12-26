# BitWave 0.65.0 – ochrana místní identity a historie

## Aktivace a obnova

V **Nastavení → Zabezpečení** ulož Zvýšený nebo Maximální profil. Po vytvoření samostatných záloh zvol **Připravit šifrování při dalším spuštění…**. Ukonči BitWave přes nabídku u hodin a po novém spuštění se ověř. Opiš obě řádky zobrazeného kódu na bezpečné místo mimo počítač. Po potvrzení správné kopie pomocí všech 64 znaků vyber **Ověřit a zašifrovat**. Potvrzuj pouze systémové výzvy, které jsi sám vyvolal.

Ochrana se zapíná výslovně. Pouhé naplánování umožní aplikaci běžet s dosavadní ochranou až do restartu. Do potvrzení převodu lze aktivaci zrušit. Jakmile začne převod, aplikace zůstane zamčená do jeho dokončení. Verze 0.65.0 nepodporuje návrat šifrovaného profilu na samotné DPAPI ani jeho použití se starší aplikací.

Po výměně TPM nebo změně klíče Hello nastav funkční TPM 2.0 a Windows Hello. Na zamčené obrazovce zvol obnovu přístupu a zadej kód. BitWave ponechá původní klíč dat a obnovovací kód a spáruje nové klíče zařízení. Před pokusem o odstranění starých klíčů znovu načte a ověří nový záznam. Pokud zařízení už původní klíče nezná, nemusí jít jejich pozůstatky z úložišť Windows odstranit.

**Samotný kód nenahrazuje zálohy.** K obnově potřebuješ i původní profil Windows se zpřístupnitelným DPAPI, soubory nastavení a hlavičku úložiště. Při ztrátě počítače, reinstalaci nebo poškození profilu použij přenosnou šifrovanou zálohu identity a samostatné zálohy místností. Místní heslo zámku z verze 0.64.0 neotevře data vázaná na TPM.

## Co se změnilo

- BitWave vytváří dvě nezávislé náhodné hodnoty. Jednu chrání neexportovatelný klíč RSA 2048 poskytovatele Microsoft Platform Crypto Provider v TPM 2.0 s OAEP-SHA-256. Druhou chrání klíč poskytovatele Microsoft Passport s povinným ověřením Windows Hello při použití. Pro tuto místní náhodnou hodnotu používá poskytovatel Passport RSA PKCS#1 v1.5. V testu tento poskytovatel odmítl OAEP-SHA-256. Každý poskytovatel při aktivaci musí prokázat rozbalení přes znovu otevřený klíč.
- Obě hodnoty jsou vstupem HKDF-SHA-256. Odvozený klíč chrání náhodný hlavní klíč dat. Pro obnovu se stejný hlavní klíč ukládá i pod odděleným náhodným 256bitovým kódem. Na disku není prostý kód. Aplikace jej nedává do schránky ani do síťových zpráv. Při obnově se úložiště zpřístupní až po novém spárování.
- Každý datový soubor přidává 52 bajtů režie. AES-256-GCM chrání přesné původní bajty DPAPI. Každý zápis má novou 16bajtovou sůl pro odvození klíče a 12bajtovou hodnotu nonce. Oddělené kontexty rozlišují data, ochranu klíčů, obnovu a ověření hlavičky.
- Převádí se identita, páry veřejných klíčů, místní seznam a stav místností, uložené přístupy, zprávy, přílohy v úložišti, segmenty a důkazy DAG, kontrolní body včetně zrcadel, záznamy rozpracovaných operací a uložené kontakty TCP relay. Otisky kontrolních bodů se počítají z původních bajtů DPAPI po ověření vnější vrstvy. Převod nemění podepsané události.
- Soubory zámku a hlavička musí být dostupné před odemčením a zůstávají pod DPAPI. Běžné předvolby, protokoly startu, názvy souborů, jejich velikosti a časy, hotové exporty, neznámé dočasné soubory po dřívějším pádu a kopie mimo spravované úložiště nejsou součástí migrace.
- Nový proces nejdřív řeší existující instanci a drží výlučný souborový zámek profilu. Aktivace probíhá při startu bez otevřených místností. Před změnou dat zkontroluje seznam a čitelnost souborů. Pak uloží hlavičku s příznakem převodu. Po každém atomickém zápisu znovu přečte výsledek. Po přerušení ověří hotové soubory a pokračuje u zbývajících. Při aktivní ochraně běžné čtení odmítne soubory bez nové vrstvy.
- Při uzamčení se přeruší přenosy, odpojí místnosti, odstraní hlavní klíč z aktivního úložiště a odpojí příjemce výsledku ověřování. Již běžící operace může před ukončením dokončit jednotlivý krok. Po odemčení se pracuje s daty v paměti. Aplikace neposkytuje izolaci od škodlivého kódu spuštěného v odemčené relaci ani ochranu před vrácením celého profilu do staršího stavu.

## Ověření verze

- Prošel formát Rustu, Clippy se zákazem varování a sestavení release pro Windows x64 se zamčenými závislostmi.
- V dočasném profilu proběhlo skutečné spárování Windows Hello a TPM 2.0 s potvrzením uživatelem. Ověření použilo systémové poskytovatele, po uložení znovu načetlo hlavičku a získalo původní testovací klíč přes obnovovací kód. Test potvrdil odstranění obou dočasných klíčů. Uživatelský profil BitWave se nepřeváděl.
- Samostatný hardwarový test ověřil dostupnost a vlastnosti TPM, vytvoření, nové otevření, rozbalení a odstranění dočasného klíče. Skryté okno kontrolovalo dostupnost Hello a reakci na simulované uspání a uzamčení. Proběhlo i odmítnutí reálného testovacího pevného odkazu NTFS.
- Test migrace identity ověřil zachování veřejného klíče, hybridního otisku, starších klíčů a přiřazení zařízení k místnostem. Při zamčení se čtení i přepsání identity odmítlo. Po odemčení bylo možné přidat další místnost.
- U testovací místnosti s 32 podepsanými zprávami a přílohou se shodovaly původní události, otisk i generace kontrolního bodu. Ověřila se oprava ze zrcadla, kompakce, přidání odpovědi a opětovné otevření. Test s hlubokou cestou odhalil problém při zveřejnění pracovních souborů ve Windows. Po úpravě prošel se stejnou délkou cesty.
- Testy v dočasných složkách ověřily přerušení převodu, simulovanou chybu zápisu před přejmenováním a opakovaný převod bez dvojitého zašifrování. Další testy pokryly neúplný kód, nesprávné klíče, změněná data, nedostupnou hlavičku, souběžné otevření profilu, opožděné ověření po zamčení a skryté okno.
- Výměna obou klíčů se ověřovala s náhradními testovacími hodnotami. Při simulovaném selhání zápisu se dál otevřela stará hlavička. Po úspěchu fungovala nová dvojice i původní kód a šifrovaný soubor se nezměnil. Fyzické vymazání TPM, odpojení napájení ani přenos skutečného profilu na jiný počítač se neprováděly. Výsledky pocházejí z funkčních testů. Neproběhl nezávislý bezpečnostní audit.
- Další specializovaný test ověřil obnovení poškozeného segmentu historie od druhého člena přes místní QUIC a následnou výměnu nové zprávy.
- Velopack připravil aktualizaci nad izolovanou přenosnou verzí 0.64.0. Prošly kontrola podpisu, porovnání obsahu přenosného ZIPu s balíčkem a sestavenými soubory, přenos aktualizace mezi místními klienty a obnova archivu v odděleném procesu s dočasným profilem.
- Celkem prošlo 275 běžných testů a 9 samostatných scénářů. Z dalších 29 testů mimo běžnou sadu tedy zůstalo 20 nespouštěných včetně měření výkonu videa, zvuku, dlouhých zátěžových testů a části testů síťových služeb. Interaktivní potvrzení Hello a kontroly TPM proběhly při vývoji stejné implementace pro toto vydání před závěrečným doplněním testů a úpravami startu a rozhraní.
- Aktualizační soubor `BitWave.bwupdate` má podpis ověřovaný aplikací. `BitWave.ozupdate` obsahuje shodná data pro starší klienty. Hlavní program ani instalátor nemají digitální podpis Authenticode. Vydání je připravené místně.

## Podklady k rozhraním Windows

- [Informace o TPM v systému Windows](https://learn.microsoft.com/en-us/windows/win32/api/tbs/nf-tbs-tbsi_getdeviceinfo)
- [Vytváření trvalých klíčů CNG](https://learn.microsoft.com/en-us/windows/win32/api/ncrypt/nf-ncrypt-ncryptcreatepersistedkey)
- [Dešifrování pomocí privátního klíče CNG](https://learn.microsoft.com/en-us/windows/win32/api/ncrypt/nf-ncrypt-ncryptdecrypt)
- [Windows Hello v aplikacích Windows](https://learn.microsoft.com/en-us/windows/uwp/security/microsoft-passport)
- [Ochrana dat pomocí DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata)
- [Příklad použití vlastností poskytovatele Passport v KeePassWinHello](https://github.com/sirAndros/KeePassWinHello/blob/master/src/AuthProviders/WinHelloProvider.cs)

Podpora vlastností poskytovatele Passport závisí na konkrétní konfiguraci Windows. Samotné zjištění přítomnosti TPM a dostupnosti Hello k zahájení převodu nestačí. Když systém nevytvoří vhodné klíče a nepotvrdí jejich funkčnost, BitWave nepřejde na náhradní softwarový klíč.
