# Každodenní práce s BitWave

[První spuštění](../README.md) · [Všechny návody](README.md)

## Chat a soubory

**Najít zprávu.** Stiskni **Ctrl+F** v chatu. Pokud hledáš i mezi místnostmi, lidmi a funkcemi, použij **Ctrl+K**. Rychlé hledání pracuje s načtenými zprávami. Pro starší zprávu v místnosti zvol **Prohledat všechny zprávy**.

**Přidat přítele.** Ve společné místnosti otevři **Přátelé → V této místnosti**. Vyber člověka a klikni na **Poslat žádost**. Po přijetí žádosti otevři jeho profil a zvol **Napsat** nebo **Volat**. Pokud potvrzení nedorazí, znovu se oba připojte ke společné místnosti.

**Stáhnout soubor.** Otevři složku v záhlaví místnosti, vyhledej nabídku a zvol **Stáhnout**. U vypršené nabídky požádej odesílatele o nové odeslání. Nabídka může zůstat v historii i po skončení platnosti. Název a velikost uvidí také noví členové s přístupem k historii.

## Poslech

Ikonou zvukové vlny v záhlaví otevři **Můj poslech**. Uprav zvlášť hovor, přijímaný přenos a zvukové pozadí. Pokud ostatní slyšíš a zvuk sdíleného okna chybí, zkontroluj hlasitost přenosu a požádej sdílejícího, aby ověřil zapnutí zvuku aplikace.

Pokud výstup po odpojení sluchátek zůstane pozastavený, postupuj podle [návodu pro zvuková zařízení](audio-devices.md). Rozpoznání odpojení závisí na ovladači a přijímači.

## Sdílení obrazovky

Při výběru okna můžeš přidat zvuk aplikace. Při sdílení celého monitoru mohou ostatní vidět i plovoucí lištu. Před spuštěním zavři citlivá okna a v náhledu ověř vybraný zdroj.

Pokud přenos nestíhá, vyber režim podle obsahu. **Kvalita** při omezeném připojení sníží nejprve snímkovou frekvenci, což se hodí pro čtení textu. **Plynulost** sníží nejprve rozlišení. Při potížích s vyšším rozlišením vyzkoušej 1080p a 30 FPS.

## Nahrávání

Následující postup popisuje [pracovní verzi](../Project-state.md). Všichni účastníci potřebují kompatibilní sestavení.

1. Sdílející zapne **Povolit nahrávání všem**. Souhlas platí i pro diváky, kteří se připojí později. Sám o sobě zápis nespustí.
2. Jeden účastník zvolí **Nahrávat** nebo **REC**. Při souběhu získá místo první zpracovaná žádost. Pokud lišta čeká na obraz, ještě se nemusí nic zapisovat.
3. Přes **Zastavit záznam** dokonči soubor. Výsledek najdeš v `%USERPROFILE%\Videos\BitWave`. Záznam obsahuje obraz a případný sdílený zvuk aplikace. Mikrofon a hovor se do něj nepřidávají.

Sdílející může zvolit **Zakázat nahrávání všem**. Přenos se pozastaví do potvrzení. Když potvrzení nepřijde včas, skončí sdílení a hovor pokračuje. Již uložené části zůstanou příjemci. Omezení platí pouze pro vestavěný záznam v BitWave. Externímu nahrávání nezabrání.

## Identita a členství

**Před změnou počítače** otevři **Nastavení → Identita → Záloha** a ulož soubor `.bwidentity`. Heslo uschovej odděleně. Záloha identity neobsahuje pozvánky, zprávy ani soukromé klíče zařízení. Pro obnovení identity se odpoj a zvol **Obnovit ze souboru**.

**Schvalování v pracovní verzi.** Při zakládání soukromé místnosti zapni **Schvalovat vstup**. Pozvánka žadateli umožní požádat o přístup. Vlastník musí být dostupný při schválení. Režim **Maximální ochrana** vyžaduje jeho dostupnost i během dalšího provozu.

Obnova správy vyžaduje vlastní přípravu. Záloha identity sama nestačí. Před nasazením samostatných uzlů projdi [předpoklady a omezení distribuované ochrany](distributed-administration.md).

## Diagnostika

1. Poznamenej si verzi, čas, typ instalace, poslední krok a očekávaný výsledek.
2. V **Nastavení → Logování → Události** omez výpis na danou oblast a dobu. Pokud záznam chybí, ověř, zda bylo logování pro danou oblast zapnuté.
3. Pro další pokus můžeš dočasně zvýšit podrobnost. V záložce **Úložiště** vyber jen potřebné období a oblasti. Před předáním ZIP zkontroluj a odeber soukromé údaje.
