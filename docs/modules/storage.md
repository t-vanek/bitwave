# Místní profil a ukládání dat

[Architektura](../../Architecture.md) · [Místnosti](rooms.md)

## Odpovědnost

Otevřít profil, uložit nastavení a historii a obnovit přerušenou práci. Fronta stahování sleduje místní požadavek. Dostupnost nabídky závisí na historii místnosti.

## Vstupní body

- [Vault](../../src/vault.rs) řídí stav profilu. [Inventář](../../src/vault/inventory.rs) rozlišuje soubory při převodu. [Trvalé zápisy](../../src/net/durable.rs) řeší ukládání na disk.
- [Archiv](../../src/net/archive.rs) souvisí se synchronizací historie. [Fronta](../../src/files/queue_store.rs) a [částečné soubory](../../src/files/partial.rs) uchovávají podklady pro pokračování přenosu.
- [Denní protokol](../../src/journal.rs) používá vlastní pravidla pro uchování záznamů.

## Rizika

Při přidání souboru do profilu ověř, zda jej zahrnuje převod a zda lze převod zopakovat po výpadku. Při obnovení stahování znovu prověř platnost nabídky i uložené bloky. Záloha identity nepřenáší celý profil.

## Ověření

V [testech profilu](../../src/vault/tests.rs) vyber `interrupt_and_resume_partial_conversion_with_disk_failure` a `another_session_cannot_open_an_active_profile`. Pro přenosy použij [testy stahování](../../src/network_tests/downloads.rs). Zkoušky obnovy prováděj se zkušebními daty.
