# ADR-001 – Přenos mezi účastníky

[Architektura](../../Architecture.md) · Stav doložený implementací

## Kontext

Dvě zařízení ve stejné místnosti se nemusejí navzájem dosáhnout přímo. Po objevení protistrany je ještě třeba navázat spojení a udržet je při změně sítě.

## Rozhodnutí

BitWave propojuje účastníky přímo a pro nedostupnou dvojici umožňuje přeposílání přes ochotného společného člena. Tato cesta má jediný mezikrok. [Vyhledávání DHT](../../src/net/dht.rs) poskytuje kontakty, seznam přítomných určuje živá relace.

## Alternativy

Pro budoucí porovnání připadá v úvahu pouze přímé spojení nebo trvale dostupná centrální infrastruktura pro přenos médií. První možnost omezuje dosažitelnost, druhá vyžaduje provoz přenosové služby.

## Důvody

[Scénář výpadku](../../src/network_tests.rs) ukazuje požadavek na změnu prostředníka a návrat přímé cesty. [Implementace přeposílání](../../src/net/relay.rs) omezuje předání na připojené členy místnosti.

## Dopady

Dosažitelnost přes jiného člena závisí na jeho dostupnosti a souhlasu. Testy musí pokrýt výpadek této cesty i návrat k přímému spojení. Samostatnou variantou je [párování přes TCP](../../src/net/tcp_pair.rs).

## Moduly

[Síť](../modules/networking.md) · [Místnosti](../modules/rooms.md) · [Video](../modules/video.md)

## Přehodnocení

Znovu posoudit při změně počtu povolených mezikroků nebo při opakovaném selhání obnovy spojení v doložené síťové konfiguraci.
