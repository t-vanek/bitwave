# Síť a relace

[Architektura](../../Architecture.md) · [ADR-001](../decisions/ADR-001-p2p-networking.md)

## Odpovědnost

Najít účastníky, navázat spojení a doručovat zprávy i média. Při výpadku sleduj stav cesty odděleně od členství v [místnosti](rooms.md).

## Vstupní body

- [Session, Input a Output](../../src/net.rs) vymezují komunikaci s klientem. [Mesh](../../src/net/mesh.rs) propojuje účastníky.
- [Místní vyhledávání](../../src/net/nearby.rs) a [DHT](../../src/net/dht.rs) pomáhají najít protistrany.
- [Přeposílání v místnosti](../../src/net/relay.rs), [TCP párování](../../src/net/tcp_pair.rs) a [obnova](../../src/net/reconnect.rs) řeší různé způsoby dosažení protistrany.

## Rizika

Nalezení účastníka ještě nedokládá spojení v obou směrech. Po změně trasy ověř, zda zpráva dorazí, zda se neobnoví ručně zastavené sdílení a zda klient respektuje rozhodnutí ostatních o přeposílání.

## Ověření

V [integračních testech](../../src/network_tests.rs) vyber `relay_requires_a_willing_common_member` a `relay_blocked_pair_failover_and_recovery`. U změny dostupnosti připojení doplň [simulaci NAT](../../src/net/nat_tests.rs). Uveď, zda zkouška použila lokální simulaci, nebo veřejnou službu.
