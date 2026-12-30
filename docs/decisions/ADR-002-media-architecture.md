# ADR-002 – Zpracování médií

[Architektura](../../Architecture.md) · Stav doložený implementací

## Kontext

Účastníci mohou mít různé možnosti zobrazení a zpracování videa. Při výpadku zdroje, změně adaptéru nebo ukončení sdílení může hovor pokračovat.

## Rozhodnutí

Hlas má vlastní [Call a Mixer](../../src/audio.rs). [Snímání](../../src/screen.rs) a [přehrávání](../../src/video.rs) využívají pro video [rozhraní nativní knihovny](../../src/av1.rs). Klienti vyjednávají společný formát podle možností příjemců.

## Alternativy

Možné směry dalšího vývoje jsou jediný pevný formát s omezenou kompatibilitou nebo více souběžných variant obrazu za cenu dalších prostředků na kódování a přenos.

## Důvody

[Testy vyjednávání](../../src/video/negotiation.rs) vyžadují souhlas všech diváků s formátem a odmítnutí zastaralých výsledků po ztrátě zařízení. [Testy opětovného připojení](../../src/network_tests.rs) rozlišují ukončení hovoru a sdílení.

## Dopady

Možnosti jediného příjemce mohou omezit společný formát. Změnu rozhraní nativní knihovny je nutné promítnout do klienta i [sestavení modulu](../../media/Build-Media.ps1). Výkon závisí na konkrétním adaptéru a režimu.

## Moduly

[Zvuk](../modules/audio.md) · [Video](../modules/video.md) · [Síť](../modules/networking.md)

## Přehodnocení

Znovu posoudit při požadavku na více obrazových zdrojů současně nebo pokud [měření](../Video-Trial.md) doloží časté omezení kvality kvůli rozdílným možnostem účastníků.
