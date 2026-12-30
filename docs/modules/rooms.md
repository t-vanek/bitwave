# Místnosti a členství

[Architektura](../../Architecture.md) · [ADR-004](../decisions/ADR-004-room-membership.md)

## Odpovědnost

Spravovat stav členů, kapacitu a oprávnění. V soukromé místnosti se schvalováním oddělit žádost o vstup od schváleného přístupu.

## Vstupní body

- [Room a RoomCapacity](../../src/room.rs) určují pravidla pro připojené účastníky.
- Žádosti a členství (`src/net/membership.rs`), kontrola vstupu (`src/net/member_gate.rs`) a moderování (`src/net/moderation_gate.rs`) ovlivňují přístup ke konkrétním akcím.
- Obnova správy (`src/net/succession.rs`) a ověřovatelé (`src/net/witnesses.rs`) mají zvláštní [provozní předpoklady](../distributed-administration.md).

## Rizika

Při snížení kapacity se liší situace stávajícího člena a nového žadatele. Při ztrátě spojení s vlastníkem rozlišuj běžné schválení a maximální ochranu. Ověř také, kdy se zpřístupní historie.

## Ověření

Použij filtr `lowering_capacity_keeps_current_members_and_blocks_new_joins` a testy členství (`src/network_tests/membership.rs`) přes `network_tests::membership::`. U změn obnovy přidej scénáře ověřovatelů (`src/net/witnesses/tests.rs`) včetně rozdělení sítě.
