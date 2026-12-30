# Sdílení obrazu a záznam

[Architektura](../../Architecture.md) · [ADR-002](../decisions/ADR-002-media-architecture.md)

## Odpovědnost

Zachytit vybraný zdroj, dohodnout podporovaný formát, přenést snímky a obnovit přehrávání po změně zařízení. Vestavěný záznam navíc vyžaduje oprávnění platné pro daný přenos.

## Vstupní body

- [Share a Grabber](../../src/screen.rs) řídí snímání. [Vyjednávání](../../src/video/negotiation.rs) porovnává možnosti účastníků.
- [Compressor a Player](../../src/video.rs) zpracovávají snímky. [Rozhraní nativní knihovny](../../src/av1.rs) zahrnuje více kodeků.
- Povolení záznamu (`src/net/recording.rs`) souvisí s ovládáním (`src/app/recording.rs`) a [místním zápisem](../../src/av1/recording.rs).

## Rizika

Po výměně adaptéru mohou dorazit výsledky předchozího měření. Při obnovení obrazu zkontroluj také frontu starých snímků. Při odvolání oprávnění musí zůstat oddělený [hovor](audio.md).

## Ověření

Použij filtry `video::negotiation::` a `network_tests::recording::`. Pro výměnu zařízení spusť [scénář DeviceLoss](../Vyvoj.md). Pro výsledek přenosu přes internet použij [měření na dvou počítačích](../Video-Trial.md).
