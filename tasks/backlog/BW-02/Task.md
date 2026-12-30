# BW-02 – Jedno aktivní nahrávání

## Metadata

```text
Stav: Návrh
Priorita: P1
Modul: video
Riziko: Vysoké
Závisí na: —
```

## Cíl

Ověřit výhradní zápis a zastavení na žádost sdílejícího.

## Výchozí stav

Oprávnění platí pro konkrétní sdílení.

## Rozsah změny

Ověření chování a zápis výsledků. Zjištěné vady eviduj samostatně.

## Mimo rozsah

Blokování externích programů.

## Kritéria přijetí

- [ ] Zapisuje jediný účastník.
- [ ] Opožděný souhlas nespustí záznam.
- [ ] Při chybějícím potvrzení zastavení skončí sdílení a hovor pokračuje.
- [ ] Dolož výsledek každého scénáře.

## Testovací scénáře

**Nahrávání.** Ve scénářích nahrávání (`src/network_tests/recording.rs`) prověř souběh dvou žádostí, opožděné potvrzení a odvolání oprávnění při přenosu.

## Výsledek implementace

—

## Nezávislé review

—

## Ověření

—

## Aktualizovaná dokumentace

—
