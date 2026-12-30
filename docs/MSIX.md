# BitWave pro Microsoft Store

MSIX pro Windows 11 24H2 x64 a novější spouští přímo desktopového klienta. V této edici se na stejném spojení dál přenáší historie, ale aplikace nepřijímá ani neposkytuje aktualizace BitWave Update Engine. Automatické spuštění BitWave po přihlášení zajišťuje ve výchozím stavu vypnutá úloha `BitWaveLogin`. Uživatel ji může povolit v Nastavení Windows v části Aplikace po spuštění.

## Zkušební balíček

Na Windows použij PowerShell 7.2 nebo novější, Windows SDK s MakeAppx a SignTool x64 a stejné nástroje jako při běžném sestavení. Nejdřív připrav závislosti Cargo a spusť `./media/Build-Media.ps1 -Destination target/release/media -TestParser`. Do MSIX se vedle knihovny BitWave.Media.dll přibalí licenční text NOTICE.md a odpovídající archiv BitWave-FFmpeg.zip se zdroji a podklady pro nové sestavení. Výstupní adresář musí být nový.

```powershell
./tools/Build-Msix.ps1 -Preview -Output ./target/msix-test
```

Skript sestaví klienta v `target/store-build`, ověří manifest, zabalí soubory a podepíše balíček jednorázovým testovacím certifikátem s platností 30 dnů. Rozbalí výsledek, porovná obsah se sestavením, zkontroluje podpis a načte videoknihovnu. Do výsledné složky uloží MSIX, veřejnou část certifikátu CER a součty SHA-256. Dočasný soubor PFX po podpisu odstraní.

Windows testovacímu certifikátu ve výchozím stavu nedůvěřuje. Skript do systému žádný certifikát neinstaluje. Pro instalační zkoušku použij oddělené testovací prostředí s Microsoft.VCLibs.140.00.UWPDesktop x64 od verze 14.0.33728.0. Před případným přidáním výslovné důvěry zkontroluj otisk certifikátu. [Microsoft popisuje dopady důvěry pro celý počítač a následné odebrání certifikátu](https://learn.microsoft.com/en-us/windows/apps/dev-tools/winapp-cli/security). Opakované sestavení vytvoří jiný klíč.

Testovací edice používá vlastní identitu balíčku `BitWave.LocalTest`. Data jsou v místním úložišti balíčku `LocalState\BitWave`. Běžný instalátor, ZIP, zkušební MSIX a finální MSIX nepoužívej jako vzájemné zálohy. Před resetem nebo odebráním MSIX exportuj identitu i místnosti mimo jeho složku. Ověř v testovacím prostředí první spuštění z nabídky Start, hovor, zachycení monitoru, přenos souboru, restart do tray a obnovu ze zálohy.

## Příprava vydání pro Store

1. V [Partner Center rezervuj název pro MSIX](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/reserve-your-apps-name?pivots=store-installer-msix). Založ produkt typu aplikace pro Windows.
2. V soukromém souboru JSON vyplň přesné hodnoty z části Product identity. Položky `Name` a `Publisher` odpovídají údajům Package/Identity, `PublisherDisplayName` údaji Package/Properties. Pro `DisplayName` použij rezervovaný název. Tento soubor neobsahuje přihlašovací údaje.

```json
{
  "Name": "",
  "Publisher": "",
  "PublisherDisplayName": "",
  "DisplayName": ""
}
```

3. Vytvoř nový balíček přímo ze zdrojů.

```powershell
./tools/Build-Msix.ps1 -IdentityFile "$HOME/BitWave-PartnerCenter.json" -Output ./target/msix-store
```

Číslo MSIX vzniká zvýšením první části verze o jedna a přidáním koncové nuly vyhrazené pro Store. Například BitWave 0.85.10 odpovídá MSIX 1.85.10.0. [Pravidla číslování verzí](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/package-version-numbering?pivots=store-installer-msix).

4. K certifikaci použij pouze výstup `BitWave-Store-*.msix` bez zkušebního podpisu. V Partner Center doplň zásady ochrany osobních údajů, popis, snímky obrazovky, věkové hodnocení a postup zkoušky se dvěma účastníky. Vysvětli oprávnění `runFullTrust` pro desktopového klienta Win32, přímá síťová spojení, grafiku DirectX 12, sdílení obrazovky a integraci s oznamovací oblastí. Mikrofon slouží pro hovory. Program běží s právy uživatele.
5. [Microsoft Store podepisuje balíček po úspěšné certifikaci](https://learn.microsoft.com/en-us/windows/apps/publish/faq/get-started-with-the-microsoft-store). Skript nic neodesílá ani nezveřejňuje. Samostatné EXE a ZIP mají vlastní distribuční postup.
