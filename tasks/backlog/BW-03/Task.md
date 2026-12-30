# BW-03 – Ověřené podmínky vstupu do místnosti

## Metadata

```text
Stav: Návrh
Priorita: P1
Modul: rooms, networking
Riziko: Vysoké
Závisí na: —
```

## Cíl

Ověřit limity a přístup žadatele k historii.

## Výchozí stav

Pracovní model přijímá kapacitu 2 až 128.

## Rozsah změny

Ověření chování a zápis výsledků. Zjištěné vady eviduj samostatně.

## Mimo rozsah

Měření výkonu při plné kapacitě.

## Kritéria přijetí

- [ ] Hodnoty mimo povolený interval jsou odmítnuté.
- [ ] Snížení limitu ponechá připojené členy a zablokuje další vstup nad limit.
- [ ] Čekající žadatel nezíská historii před schválením.
- [ ] Dolož vstupy a výsledky.

## Testovací scénáře

**Členství a kapacita.** Projdi testy členství (`src/network_tests/membership.rs`) a [omezení kapacity](../../../src/room.rs). Prověř hranice 1, 2, 128 a 129 i snížení limitu pod aktuální počet členů.

## Výsledek implementace

—

## Nezávislé review

—

## Ověření

—

## Aktualizovaná dokumentace

—
