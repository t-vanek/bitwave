# ADR-004 – Vstup do chráněné místnosti

[Architektura](../../Architecture.md) · Pracovní implementace podle [stavu projektu](../../Project-state.md)

## Kontext

V místnosti se schvalováním má vlastník osobně rozhodovat o přístupu. Člověk, který získal pozvánku, může stále čekat na schválení.

## Rozhodnutí

Pozvánka a záznamy členství (`src/net/membership.rs`) jsou oddělené. Úvodní výměna zpráv (`src/net/member_gate.rs`) proběhne před běžnou synchronizací profilu, historie a seznamu členů. Maximální ochrana navíc vyžaduje průběžnou dostupnost vydávajícího zařízení.

## Alternativy

Pro jiné scénáře lze použít místnost bez schvalování nebo vyžadovat průběžné potvrzení při každé relaci. Liší se dostupností při odpojení vlastníka a kontrolou nad pozdějším vstupem.

## Důvody

Testy členství (`src/network_tests/membership.rs`) vyžadují odmítnutí žadatele před přístupem k historii a ukončení relace s maximální ochranou po výpadku vydavatele. Stejné testy kontrolují dopad odebrání člena.

## Dopady

Způsob schválení mění podmínky dostupnosti. Při úpravě pořadí síťových událostí ověř přístup čekajícího klienta i klienta, kterému byla práva odebrána. [Distribuovaná ochrana](../distributed-administration.md) má další požadavky na provoz a obnovu správy.

## Moduly

[Místnosti](../modules/rooms.md) · [Síť](../modules/networking.md) · [Úložiště](../modules/storage.md)

## Přehodnocení

Znovu posoudit při požadavku na vstup nového člena bez přítomnosti vlastníka nebo při změně pravidel pro přístup k dřívější historii.
