# BitWave 0.79.0 pro Windows x64

## Rozložení a navigace

| Scénář | Ověřený výsledek |
| --- | --- |
| Geometrie záhlaví | Pro každou celočíselnou šířku od 860 do 1 920 bodů prošla kontrola hranic a překryvů ovládacích prvků se sbaleným i otevřeným panelem a s odznakem nepřečtených zpráv i bez něj. |
| Úzké okno | Při šířce 860 bodů se seznam místností sbalí do ikon. Seznam členů se otevře přes chat a po zavření nezmění volbu pro širší okna. |
| Malá a široká místnost | V okně 1 040 × 680 bodů má chat s jediným účastníkem ve výchozím stavu šířku 792 bodů. Při šířce 1 280 bodů se po příchodu dalšího účastníka automaticky zobrazí seznam členů. |
| Přepínání | Testy ověřily uchování ruční volby po restartu, načtení staršího nastavení a návrat ze soustředění na sdílený obraz klávesou Esc. |
| Rychlá navigace | Přátelé, Soukromé zprávy a Stahování otevřely odpovídající dialog. Koncept zůstal zachovaný a otevřený dialog bránil označení zakrytého chatu za přečtený. |
| Nabídka místnosti a profil | Simulovaná kliknutí ověřila oddělené nastavení místnosti a aplikace, opuštění místnosti i přístup k profilu člena. |
| Složky a obrázky | Přetažení uložené místnosti do složky neotevřelo chat. Obrázek se zachoval po přejmenování a test změny v jiné místnosti potvrdil nezávislost na aktivním profilu. |
| Stahování | Přehled ovládá původní fronty. Testy rozlišily dvě skupiny, obsloužily správný přenos a ověřily prázdnou frontu a zamknutí. |
| Hovor v jiné místnosti | Samostatné testy s tichým výstupem ověřily zachování původního spojení a zablokovaného Push to Talk. Mikrofon se neotevíral. |

## Kontroly vydání

- Běžné testy prošly pro klienta (471) a aktualizační engine (15). Samostatně prošly čtyři testy Windows a zvuku a čtyři kontroly vydání. Celkem uspělo 494 různých testů.
- Formátování, Clippy pro všechny cíle se zákazem varování a sestavení všech programů v režimu release prošly.
- BitWave Update Engine ověřil podepsanou aktualizaci. Na dočasném profilu proběhl přechod z 0.78.0, oprava instalace, přenos aktualizace a obnova historie. Kontrolní součty jsou v souboru SHA256SUMS.txt. Instalátor nemá podpis Authenticode.

## Rozsah ověření

Náhledy pro 860 × 590, 1 000 × 620, 1 040 × 680 a 1 440 × 770 bodů vznikly softwarovým vykreslením výstupu egui s ukázkovými členy, zprávami a stavem spojení. Sloužily k vizuální kontrole obsahu okna. Systémový titulek, různá nastavení DPI a fyzické monitory nebyly ověřeny na živé ploše. Výpočty šířky jsou v logických bodech.

Zbývajících 34 volitelných testů nebylo spuštěno. Zahrnují například dlouhodobou zátěž GPU, přenos 20 GiB, síťové testy s veřejnými službami a testy TPM nebo Windows Hello. Vydání nebylo instalováno do běžného profilu ani zveřejněno.
