# Distribuovaná ochrana místnosti

> Návod popisuje [rozpracované funkce](../Project-state.md). Uvedené postupy a testy vyžadují odpovídající vývojovou verzi.

Tento režim je určen pro skupiny, které mají čtyři samostatně spravovaná zařízení s Windows a stabilní adresou dostupnou přes UDP. Používá tři hlasy ze čtyř. Nejdříve jej vyzkoušejte v samostatné místnosti. Implementace vícefázového hlasování v BitWave zatím nemá externí bezpečnostní audit.

## Před aktivací

- Použijte aktuální BitWave u všech členů a ověřovatelů. Počítač s aktivní správou nesmí být jedním z ověřovatelů. Rozdělte správu uzlů mezi nezávislé provozovatele, účty a sítě. Aplikace umí ověřit čtyři různé veřejné klíče, jejich skutečnou nezávislost musí posoudit provozovatelé.
- Vlastník nejdřív v místnosti se schvalováním aktivuje běžnou obnovu se třemi klíči, uloží certifikát a odděleně zálohuje identitu. Zkontrolujte otisky místnosti i aktuální generace nezávislou cestou.
- Provozovatelům předejte jen aktuální certifikát místnosti. Obsahuje údaje pozvánky. Nikdy jim neposílejte privátní obnovovací klíče, hesla ani zálohu identity.
- Každý uzel musí být přímo dosažitelný z ostatních uzlů i od klientů. Použijte stabilní IP a stejný vnitřní i vnější port UDP. Klient používá přímo adresy z ověřené konfigurace. DHT může pomoci najít účastníky místnosti, o správě nerozhoduje.
- Kontakty a IP uzlů se stanou součástí certifikátu. Ověřovatelé pracují s identifikátory profilů, zařízení, členstvím, oprávněními a podepsanými veřejnými příkazy moderace. Nedostávají komunikační klíč, zprávy, hlas, obraz ani soukromé poznámky.

## Spuštění samostatného uzlu

V PowerShellu v adresáři s bitwave.exe spusťte na každém počítači inicializaci. V ukázce nahraďte dokumentační adresu vlastní dosažitelnou IP. Použijte novou složku pro každou místnost a uzel.

```powershell
$node = Join-Path $env:LOCALAPPDATA 'MojeUzly\MistnostA'
$cert = (Resolve-Path '.\mistnost.bwrecovery').Path
$exe = (Resolve-Path '.\bitwave.exe').Path
$init = Start-Process -FilePath $exe -ArgumentList @('--witness-init', ('"' + $node + '"'), '192.0.2.10:46510', ('"' + $cert + '"')) -WindowStyle Hidden -Wait -PassThru
if ($init.ExitCode -ne 0) { throw 'Inicializace selhala. Zkontrolujte certifikát a cílovou složku.' }
Get-Content -LiteralPath (Join-Path $node 'contact.txt')
```

Každý provozovatel vrátí jeden řádek ze souboru `contact.txt`. Zkontrolujte klíče a adresy a spojte čtyři řádky do stejného souboru `uzly.txt` v ASCII nebo UTF-8 bez BOM. Každý řádek má tvar `veřejný_klíč@IP:port`. Na všech čtyřech zařízeních spusťte ověřovatele pod stejným místním účtem, pod kterým byl daný uzel vytvořen.

```powershell
$nodes = (Resolve-Path '.\uzly.txt').Path
$server = Start-Process -FilePath $exe -ArgumentList @('--witness', ('"' + $node + '"'), ('"' + $nodes + '"')) -WindowStyle Hidden -PassThru
$server.Id
```

Proces běží na pozadí. Po restartu zopakujte spuštění se stejnou složkou a stejným seznamem. Při prvním spuštění si uzel seznam uloží. Změnu adresy řešte převodem na novou sadu. BitWave automaticky nenastavuje firewall, přesměrování portů ani spouštění při startu Windows.

Privátní klíč, závazná konfigurace a otisk posledního zápisu jsou chráněny Windows DPAPI v `%LOCALAPPDATA%\BitWaveWitness`. Složku uzlu nekopírujte do dalších instalací. Při návratu samotného souboru stavu ze staré zálohy se hlasování zablokuje. Návrat celého systému včetně všech ochranných souborů nebo klon aktivního uzlu tato pojistka neodhalí. Takový uzel odstavte.

## Nezávislí schvalovatelé omezení

Před první aktivací v2 určete tři nezávislé držitele. Každý na svém zařízení v **Nastavení → Identita → Obnova správy** načte certifikát místnosti a ověří oba otisky. V části **Ochrana převzatých zákazů a schvalovací klíče** zvolí **Vytvořit samostatný schvalovací klíč**, zadá heslo dvakrát a uloží soukromý soubor. Vlastníkovi předá výhradně zobrazený veřejný kontakt. Ten platí jen pro tuto místnost. Každý soukromý soubor s heslem uschovejte zvlášť. Při ztrátě dvou souborů nelze sadu vyměnit ani předčasně zrušit chráněná omezení.

Při aktivaci vložte tři veřejné kontakty pod seznam uzlů. Držitelé původních obnovovacích klíčů musí před podpisem ověřit, že uvedené otisky odpovídají nezávislým lidem a zařízením. Kdo ovládá dvě soukromé části, může udělit oba souhlasy. Různé veřejné klíče samy nezávislost nedokazují.

## Přechod z dřívější distribuované verze

Tento postup je určen pro uzly původního protokolu v1. Nejdříve se starou verzí dokončete veškerá hlasování a převzetí. Ověřte stejnou aktivní generaci a poslední rozhodnutí na všech uzlech, opusťte místnost a zastavte staré procesy. Na každém zařízení pod původním účtem se stejnou složkou a stejným souborem kontaktů proveďte jednorázový převod. Použijte proměnné z příkladu výše.

```powershell
$upgrade = Start-Process -FilePath $exe -ArgumentList @('--witness-upgrade', ('"' + $node + '"'), ('"' + $nodes + '"')) -WindowStyle Hidden -Wait -PassThru
if ($upgrade.ExitCode -ne 0) { throw 'Převod se nezdařil. Nezakládejte nový uzel místo původního.' }
```

Po převodu znovu spusťte uzly přepínačem `--witness`. Nedokončené hlasování, chybějící potvrzení nebo odlišná sestava převod blokují. Starý stav lze použít jen jako výchozí podklad pro novou obnovu. K přechodu potřebujete všechny tři dosavadní obnovovací klíče. Přidejte samostatné schvalovatele a dokončete postup níže. Starší klienti novou relaci neotevřou. Po převodu neobnovujte starou instalaci ze zálohy.

## Zapnutí a obnova

1. Opusťte místnosti a zachovejte místní kopie. V **Nastavení → Identita → Obnova správy** vyberte místnost a otevřete obnovu nebo výměnu klíčů.
2. Zapněte **Distribuovanou ochranu** a vložte stejné čtyři řádky. Aktivace a výměna ověřovatelů vyžadují všechny tři původní klíče. Při běžné obnově se stejnou sestavou stačí dva ze tří a původní identita. Při předání vlastnictví jsou potřeba všechny tři klíče a oba profily.
3. Připravte novou sadu tří klíčů. Ověřte otisk celé žádosti i všechny čtyři kontakty u každého držitele. Vstup při této operaci zůstává uzavřený. Pokud je k dispozici ověřený snímek, načtěte ho kvůli známým omezením. Po obnově ověřte zařízení a role znovu.
4. Spusťte aktivaci a vyčkejte potvrzení. Při obnově již distribuované místnosti nejprve dosavadní uzly závazně zmrazí starou generaci. Po bezpečnostní prodlevě alespoň 18 sekund potvrdí její ukončení. Teprve poté mohou tři cílové uzly potvrdit novou správu. Při přerušení otevřete na tomtéž zařízení **Pokračovat v aktivaci**. Ztráta tohoto zařízení uprostřed zmrazeného přechodu může způsobit trvalou nedostupnost.
5. Uložte nový certifikát a bezpečně jej předejte členům. Členové ověří oba otisky a přijmou jej v obnově správy. Při prvním přechodu staré izolované kopie nemohou o změně vědět. Garantovat ochranu lze až účastníkům, kteří důvěryhodně přijali distribuovaný režim.
6. V **Nastavení místnosti → Členství a zařízení** zkontrolujte počet potvrzení, pořadí rozhodnutí a zbývající čas platnosti. Udržujte vlastníka online.

Pokud o obnovu stejné distribuované místnosti požádají dvě zařízení a druhé uspěje, načtěte na prvním jeho nový certifikát. Ověřte oba otisky jinou cestou a zvolte **Přijmout jinou obnovu potvrzenou kvórem**. Klient odstraní rozpracovanou změnu až po ověření aktuální správy. Při úplně prvním zapnutí chybí původní společná sada uzlů. Potvrďte jen jednu žádost o aktivaci.

### Co ověřují uzly a členové

Při obnově již distribuované místnosti sestaví původní uzly ze stejného zmrazeného stavu seřazený snímek omezení. Přenášejí se zrušená členství, zákazy vstupu a další trvající příkazy včetně skrytí konkrétní zprávy. Omezení chatu a mikrofonu daná rolí se pro známé aktivní profily uloží samostatně. Jednorázová varování, odpojení a vykázání se neopakují. Zrušená členství a zákazy vstupu brání převzetí stejným profilem. Převzaté omezení komunikace platí i pro vlastníka.

Původní kvórum potvrdí otisky obou sestav a generací, zmrazeného registru a pravidel, úplného snímku a dosavadního řetězce důkazů. Cílové uzly před přijetím ověří obsah a trvale zapíší stav. Při výměně sady jej mohou převzít přímo od předchozích uzlů nebo přes klienta. Po potvrzeném ukončení původní generace stačí jedna úplná ověřitelná kopie dostupná na původním nebo cílovém uzlu a živé kvórum cílové sestavy. Chybí-li všechny kopie, nelze pokračovat. Při opakování na stejné čtveřici musí být dostupné tři uzly i pro převzetí.

Při připojení ověřuje klient řetězec potvrzení v2 od výchozího certifikátu a aktuální stav kvóra. Veřejné důkazy obsahují otisky. Samotný snímek obsahuje identifikátory a omezení. K převzetí neslouží veřejný seznam členů ani DHT. V přehledu členství jsou poslední čtyři rozhodnutí a jejich otisky.

Při prvním zapnutí ochrany u místnosti bez dosavadního kvóra ověřte dostupný snímek zvlášť. Co nebylo potvrzeno v původním stavu, nelze nezávisle rekonstruovat. Ochrana se vztahuje na známé profily. Nevylučuje soukromé sdílení dat ani vytvoření jiné identity.

### Zrušení omezení a výměna schvalovatelů

1. Vlastník opustí místnost a v přehledu obnovy vybere aktuální certifikát. V části **Ochrana převzatých zákazů a schvalovací klíče** načte omezení z kvóra. U konkrétního záznamu připraví žádost a uloží ji do souboru. Při výměně celé sady místo výběru omezení vloží tři nové kontakty.
2. Dva dosavadní držitelé samostatně načtou aktuální certifikát a stejnou žádost. Ověří profil, rozsah změny, otisk místnosti a žádosti nebo otisky nových klíčů. Každý připojí svůj podpis a uloží soubor pod novým jménem.
3. Vlastník otevře jeden podepsaný soubor, připojí druhý souhlas a předloží změnu kvóru. Pokud mezitím proběhlo jiné rozhodnutí, je zapotřebí nová žádost. Odemknutí zrušeného členství neobnoví přístup automaticky. Vlastník musí ještě povolit a schválit novou žádost o vstup.

Omezení s termínem vypršení v registru zůstává, dokud kvórum nepotvrdí vypršení. Aktivní klienti o ně žádají automaticky. Počítejte s rezervou alespoň 30 sekund a s prodloužením při výpadku. Hodiny poctivých uzlů musejí být přesné s chybou menší než 30 sekund. Při skoku proti průběžnému časovači o pět sekund a více uzel pozastaví nové hlasy pro vypršení. Zkontrolujte hodiny a uzel restartujte. Klonování počítače a společný chybný čas většiny uzlů tato kontrola nepokrývá.

Před zmrazením i při pokračování přerušeného pokusu mohou původní uzly samostatným rozhodnutím potvrdit časovou hranici pro již vypršelé zákazy. Klient navrhuje hranici jednu minutu před svým aktuálním časem. Každý hlasující uzel kontroluje vlastní rezervu. Jestliže předávání vlastnictví zastaví právě skončený zákaz kandidáta, vyčkejte alespoň minutu, ověřte hodiny a opakujte pokus. Při obnově ze zálohy se použije uložená potvrzená hranice.

Snímek má limit 512 KiB, samostatný registr pojme až 1 024 převzatých omezení a zrušená členství musí ponechat prostor v registru pro vlastníka. Překročení kapacity přechod zastaví ještě před zmrazením. Nikdy nezkracujte seznam ani neodstraňujte ručně soubory rozpracované aktivace.

Při výměně sady připravte čtyři nové nezávislé uzly z posledního certifikátu. Dosavadní čtveřici ponechte dostupnou až do potvrzení přechodu. Dříve odpojeným členům předejte aktuální certifikát důvěryhodnou cestou. Při předávání vlastnictví ponechte místo pro záznam o odebrání původního vlastníka. Je-li registr plný, musí původní vlastník nejdřív uvolnit místo. Při ztrátě dvou uzlů neexistuje nouzové přepnutí zpět na správu bez kvóra.

## Chování při výpadku

| Situace | Důsledek |
| --- | --- |
| Tři spolupracující uzly a dostupný vlastník | Je možné pokračovat ve správě. |
| Dvě skupiny po dvou uzlech | Žádná nepotvrdí nové změny. Relace bez nového potvrzení vyprší. |
| Původní vlastník má nadále kvórum, nový jej nemá | Původní správu zatím nelze odvolat. |
| Závazné zmrazení bez dokončené aktivace | Stará generace přestane vydávat potvrzení. Nová správu zatím nepřevezme. |
| Restart, uspání nebo nejistý čas klienta | Relace vyžaduje nové ověření. |

Klient žádá o nové potvrzení přibližně po čtyřech sekundách. Platnost 15 sekund běží od odeslání vlastní výzvy. Odhad bezpečného vypršení počítá s běžícími hodinami a s rozdílem jejich rychlostí menším než rezerva mezi 15 a 18 sekundami. Delší zastavení časovače, nedetekované vrácení celé virtuální mašiny nebo úmyslná změna klienta jsou mimo tuto garanci.

Bezpečnost předpokládá nejvýše jeden vadný nebo škodlivý uzel ze čtyř a důvěryhodné obnovovací klíče. Dostupnost vyžaduje tři spolupracující uzly s dostatečně rychlým spojením. Zpoždění může zabránit dokončení. Distribuovaná ochrana nevymaže dříve získané kopie zpráv ani nezabrání upraveným klientům v soukromé výměně starých dat.
