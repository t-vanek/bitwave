# BW-01 – Předvídatelný návrat sluchátek

## Metadata

```text
Stav: Návrh
Priorita: P1
Modul: audio
Riziko: Střední
Závisí na: —
```

## Cíl

Ověřit obnovu poslechu bez nechtěného zapnutí mikrofonu.

## Výchozí stav

Detekce závisí na ovladači a přijímači.

## Rozsah změny

Ověření chování a zápis výsledků. Zjištěné vady eviduj samostatně.

## Mimo rozsah

Změny výchozích zařízení Windows.

## Kritéria přijetí

- [ ] Po detekovaném odpojení se poslech pozastaví.
- [ ] Návrat stejného zařízení zachová předchozí hlasitost a ruční ztlumení.
- [ ] Mikrofon se sám nezapne.
- [ ] Dolož typ výstupu, režim a pozorování po návratu.

## Testovací scénáře

**Sluchátka.** Podle [návodu](../../../docs/audio-devices.md) vyzkoušej odpojení během hovoru s automatickým přepínáním vypnutým i zapnutým. Začni testy v `src/app/voice/automatic.rs`.

## Výsledek implementace

—

## Nezávislé review

—

## Ověření

—

## Aktualizovaná dokumentace

—
