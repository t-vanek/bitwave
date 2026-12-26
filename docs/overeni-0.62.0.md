# BitWave 0.62.0 – kontrola ochrany dat a soukromí

**Výsledek**  
Ověřené scénáře připraveného sestavení pro Windows x64 prošly. Uživatelova volba ztlumení zvuku přenosu přežije návrat do místnosti. Při sdílení monitoru BitWave posílá obecná oznámení ze všech karet. Obsah přenosného ZIPu odpovídá podepsané aktualizaci.

Kontrola vychází ze zdrojů 0.61.0 a nového sestavení 0.62.0. Šest rolí AI pracovalo v jednom prostředí. Analytik a odborník na bezpečnost posoudili požadavky a existující opatření. Reviewer porovnal chování médií před opravou a po ní. Role whitehat připravila uživatelské akceptační scénáře. Programátor a tester se odděleně věnovali opravě a testům. Neproběhl externí audit, penetrační test ani posouzení matematické odolnosti kryptografie.

## Změny ověřené na běžných uživatelských postupech

| Chování v předchozí verzi | Změna v 0.62.0 | Jak se ověřila |
|---|---|---|
| Po přepnutí karty nebo návratu vysílajícího se mohl znovu zapnout ručně ztlumený zvuk sdíleného okna. Aplikace ztotožňovala ztlumení s chybějícím přehrávačem. | Volbu uchovává každá otevřená místnost zvlášť. Platí do ručního zapnutí nebo do opuštění místnosti. | `shared_audio_mute_survives_tab_switch_and_presenter_reconnect` kontroluje přepnutí, návrat, ztrátu vysílajícího a opuštění místnosti. |
| Indikátor obnovy mohl zhasnout už při navázání síťového spojení. | Při obnově čeká na potvrzenou účast alespoň jednoho člena. | `media_reconnect_stop_share_keeps_muted_call` a `media_reconnect_hang_up_keeps_shared_application_audio` kontrolují obě strany i samostatné ukončení hovoru a sdílení. |
| Lišta při čekání na diváky dál ukazovala běžné vysílání. | Kódování se pozastaví i při zahájení bez diváků. Lišta upřesní, že snímání pokračuje. | Stav enkodéru a obnovení obrazu pokrývá `background_screen_reaches_only_original_room_and_stops_from_bar`. Popisek prošel kontrolou kódu. |
| Nový profil zobrazoval náhledy zpráv. Při sdílení monitoru se pro oznámení používaly běžné předvolby. | Nový profil má náhledy vypnuté. Dříve uložená volba se načte. Při sdílení monitoru se místní panel zavře a další oznámení používají obecný text. | `monitor_sharing_hides_all_rooms_and_restores_explicit_previews` a `preview_requires_explicit_choice_and_read_error_hides_first_message` kontrolují i příchody, odchody, čítač a chybu načtení voleb. |

## Kontrola existujících opatření

| Oblast | Kontrolovaná implementace | Ověřené příklady |
|---|---|---|
| Připojení | `src/net/security.rs` a `src/net/volunteer_tls.rs` vyžadují TLS 1.3 a X25519MLKEM768 na kontrolovaných spojeních. | `hybrid_required_both_directions`, `relay_tls_rejects_classical_before_pairing`, `hybrid_status_three_members_and_departure` |
| Přenos dat | `src/net/content.rs` používá ChaCha20-Poly1305 a odděluje klíče podle spojení, směru a účelu. | `encrypted_control_and_screen_are_bound_to_session_direction_and_purpose`, `encrypted_audio_allows_reordering_without_replay`, `encrypted_history_uses_distinct_request_reply_and_stream_keys` |
| Identita a historie | Stávající ověřování podepsané historie, vazby na místnost, Merkle skupin a přechodu mezi epochami zůstalo zachované. | `hybrid_binding_and_history_are_channel_and_scope_bound`, `hybrid_checkpoint_covers_every_byte_and_room`, `merkle_groups_forwarded_after_author_leaves`, `epoch_rotation_notifies_online_peers_and_disconnects` |
| Profil a přenosné zálohy | `src/net/history.rs` používá Windows DPAPI. `src/net/archive/backup.rs` a `src/net/identity.rs` chrání přenosné zálohy pomocí AES-256-GCM s klíčem odvozeným z hesla zálohy. | `tabs_are_protected_and_damage_does_not_trigger_legacy_rejoin`, `encrypted_room_backup_roundtrip`, `verify_release_restore` |
| Mikrofon a obnovení spojení | Potvrzení členství před obnovením médií, stav mikrofonu a obsluha zkratky při vysílání. | `push_to_talk_drops_blocks_immediately_on_release`, `media_reconnect_preserves_mute_audio_and_manual_stop`, `background_call_controls_preserve_original_connection` |
| Vydání | `src/updates.rs` ověřuje podpis ECDSA a verzi. `tools/Verify-Release.ps1` ověřuje návaznost na předchozí vydání a porovnává obsah balíčků. | `check_signed_release`, `transfer_signed_update`, `verify_release_restore` |

## Výsledky

- Kontrola formátu a Clippy pro všechny cíle s chybou při každém varování prošly.
- Běžná sada sestavení Release měla 239 úspěšných testů a 23 testů určených k samostatnému spuštění.
- Tři testy Windows využily tichý zvukový výstup. Dva hardwarové testy AV1 použily syntetický obraz včetně 4K HDR. Ověřily fronty DirectX 12 a obnovu po chybějícím snímku.
- Tři testy vydání ověřily podpis, přípravu aktualizace z 0.61.0 v oddělené instalaci, místní P2P přenos a obnovu ve zkušebním profilu. Před trvalou kompakcí i po ní obnova vrátila 48 záznamů a 52 událostí.
- Skript pro kontrolu vydání navíc porovnal soubory v přenosném ZIPu včetně spouštěče, aktualizátoru, programu, modulu médií a dokumentace s obsahem podepsané aktualizace. Spuštění popisuje README v části **Nové vydání**.
- Dvě další zkoušky na místním QUIC spojení ověřily přenos historie se 17 000 událostmi a obnovu části historie od online člena. Oba klienti po obnově dosáhli shodného kontrolního bodu. Testy `mesh_17k_ordered_catchup` a `repair_from_online_member` pracovaly s dočasnými daty.

Celkem prošlo **249 různých testů z 262**. Zbývajících 13 samostatných testů se v této kontrole nespouštělo. Patří mezi ně živé snímání oken, některé dlouhé zátěžové testy, část variant enkodéru a zkoušky veřejné sítě.

## Meze ochrany

- **Sdílení obrazovky.** Přenášená plocha obsahuje otevřený chat, oznámení jiných programů i to, co Windows již zobrazil. Změna se vztahuje na nová oznámení BitWave. Přezkoumal se společný text pro Windows a egui, bez vizuálního ověření nativní bubliny na druhém počítači.
- **Přenos.** Klient ověřuje svoje spojení. U vzdálených dvojic využívá hlášení účastníků. Oprávněný příjemce vidí doručená data a síťová metadata zůstávají pozorovatelná. Testy obnovy simulovaly výpadky na místních klientech. Neproběhlo fyzické přepnutí mezi poskytovateli internetu ani živé snímání uživatelského mikrofonu.
- **Místní údaje.** Ochrana historie je vázaná na účet Windows. Heslo místnosti řídí přístup do místnosti. Dříve stažená data zůstávají u příjemce i po změně hesla. Export místnosti obsahuje údaje pro přístup, identita má samostatnou zálohu.
- **Distribuce.** Aktualizaci podepsal vydavatel klíčem BitWave. Samostatný instalátor a spustitelný soubor nemají podpis Authenticode. SHA-256 slouží ke kontrole shody souborů s tímto vydáním. Pro širší distribuci doporučujeme přidat Authenticode a zkoušku na druhém počítači s čistým profilem Windows.
