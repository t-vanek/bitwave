# Architektura BitWave

Mapa popisuje pracovní strom. Dostupnost funkcí v konkrétním vydání ověř ve [stavu projektu](Project-state.md). Začni u scénáře, který měníš. Další modul otevři až při přechodu přes jeho rozhraní.

## Jak spolu části komunikují

- [Desktopový klient](src/main.rs) získá přístup k profilu a spustí rozhraní. Stav obrazovek drží [BitWave](src/app.rs). Provozní záznamy používají [společný denní protokol](src/journal.rs).
- [Session](src/net.rs) spojuje klienta se sítí přes zprávy `Input` a `Output`. Události mění stav místnosti. Doručení přes funkční spojení samo o sobě nezaručuje oprávnění k akci.
- Hlas a sdílení mají vlastní zdroje, fronty a řízení. Sdílení obrazu využívá nativní knihovnu. Při změně formátu ověř dohodu mezi účastníky i místní přehrávání.
- [Spouštěč](src/bin/bitwave-engine/main.rs) spravuje přechody mezi verzemi samostatné distribuce. [Web](web/src/main.rs) má vlastní sestavení a připravuje ke stažení už vytvořené balíčky.

## Mapa modulů

| Kde začít | S čím počítat při změně |
| --- | --- |
| [Rozhraní](docs/modules/ui.md) | Navigace, aktivní místnost, uzamčení a rozepsané zprávy |
| [Místnosti](docs/modules/rooms.md) | Kapacita, schvalování, oprávnění a viditelnost historie |
| [Síť](docs/modules/networking.md) | Přímé spojení, prostředník, návrat po výpadku |
| [Zvuk](docs/modules/audio.md) | Změny zařízení, ztlumení, souběh hlasu a přehrávání |
| [Video](docs/modules/video.md) | Snímání, společný formát, obnova obrazu a nahrávání |
| [Úložiště](docs/modules/storage.md) | Stav profilu, přerušení zápisu, oddělení příloh a historie |
| [Aktualizace](docs/modules/updates.md) | Obsah balíčku, spuštění, potvrzení a návrat |
| [Web](docs/modules/web.md) | Shoda popisu funkcí a stahovaných souborů s verzí |

## Rozhodnutí

Záznamy ADR zachycují současné uspořádání podle odkazovaných zdrojů. Alternativy slouží k budoucímu posouzení. Historické úvahy autorů nejsou doložené.

1. [ADR-001 — Přenos mezi účastníky](docs/decisions/ADR-001-p2p-networking.md)
2. [ADR-002 — Zpracování médií](docs/decisions/ADR-002-media-architecture.md)
3. [ADR-003 — Aktualizace a návrat](docs/decisions/ADR-003-update-engine.md)
4. [ADR-004 — Vstup do chráněné místnosti](docs/decisions/ADR-004-room-membership.md)

Při změně rozhodnutí přidej záznam s dalším číslem a odkazem na původní ADR. Uveď podklady, dopad na ostatní moduly a podmínku pro nové posouzení. Postupy sestavení a testování udržuj v [návodu pro vývoj](docs/Vyvoj.md).
