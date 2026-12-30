# Uživatelské rozhraní

[Architektura](../../Architecture.md) · [Příručka](../Prirucka.md)

## Odpovědnost

Zpracovat vstupy v okně i příkazy z Windows a zobrazit aktuální stav uživatele, místnosti a přenosů. Při změně zobrazení zachovat rozpracovaný obsah a respektovat uzamčení aplikace.

## Vstupní body

- [BitWave a eframe::App::update](../../src/app.rs) řídí průběh snímku. [Úvodní obrazovka](../../src/app/home.rs) a [navigace](../../src/app/navigation.rs) směrují uživatele k funkcím.
- [Editor zprávy](../../src/app/composer.rs) spolupracuje s [konverzacemi](../../src/app/social.rs).
- [Zkratky](../../src/app/shortcuts.rs) a nabídka hlavního panelu (`src/app/jump_list.rs`) přijímají akce mimo běžnou navigaci.

## Rizika

Změna aktivní karty nesmí odeslat koncept do jiné místnosti. Příkaz hlavního panelu může přijít během hovoru, otevřeného dialogu i uzamčení. Ověř také skryté okno a návrat z oznamovací oblasti.

## Ověření

Použij filtry `jump_list_navigates_without_joining_or_submitting_drafts` a `jump_list_respects_privacy_modals_and_settings_guards`. Ručně ověř ovládání klávesnicí, úzké okno a obnovu původního konceptu.
