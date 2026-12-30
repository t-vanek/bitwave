# Zvuk hovoru a přehrávání

[Architektura](../../Architecture.md) · [ADR-002](../decisions/ADR-002-media-architecture.md)

## Odpovědnost

Zachytit mikrofon, směrovat zvuk do správného výstupu a zachovat volbu uživatele při změně dostupných zařízení. Poslech, mikrofon a zvuk sdílené aplikace mají různé stavy.

## Vstupní body

- [Call a Mixer](../../src/audio.rs) řídí vstup a míchání. [Zařízení](../../src/audio/devices.rs) poskytují dostupné porty.
- Stav připojení (`src/app/voice/connection.rs`) a automatické přepínání (`src/app/voice/automatic.rs`) spojují zjištěný stav s předvolbami.
- [Opus](../../src/audio/opus.rs) zpracovává hlas pro [síť](networking.md).

## Rizika

Po změně výchozího zařízení může být původní výstup krátce nedostupný. Ověř zvlášť přerušení poslechu, ruční ztlumení a opětovné zapnutí mikrofonu. Některé přijímače nehlásí odpojení.

## Ověření

Začni filtrem `headphone_disconnect_` v [testech klienta](../Vyvoj.md). Na skutečném zařízení zopakuj [odpojení a návrat](../audio-devices.md) při zapnutém i vypnutém automatickém přepínání. Zapiš typ připojení a předchozí stav ztlumení.
