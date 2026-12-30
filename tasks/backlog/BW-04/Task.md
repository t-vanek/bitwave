# BW-04 – Obnova správy při výpadku

## Metadata

```text
Stav: Návrh
Priorita: P1
Modul: rooms, networking
Riziko: Vysoké
Závisí na: BW-03
```

## Cíl

Doložit dostupnost rozhodnutí během výpadku a po něm.

## Výchozí stav

Distribuovaná správa pracuje se třemi ze čtyř hlasů.

## Rozsah změny

Ověření chování a zápis výsledků. Zjištěné vady eviduj samostatně.

## Mimo rozsah

Zásahy do provozních uzlů a externí audit.

## Kritéria přijetí

- [ ] Popiš, které rozhodnutí prošlo se třemi hlasy, které zůstalo zablokované se dvěma a jak se uzly po návratu shodly na aktuálním stavu.
- [ ] Záznam nesmí obsahovat kontakty, certifikáty ani soukromé klíče.

## Testovací scénáře

**Obnova správy.** Porovnej [provozní návod](../../../docs/distributed-administration.md) s testy ověřovatelů (`src/net/witnesses/tests.rs`). Na oddělené zkušební konfiguraci ověř dostupnost tří a poté jen dvou ze čtyř uzlů.

## Výsledek implementace

—

## Nezávislé review

—

## Ověření

—

## Aktualizovaná dokumentace

—
