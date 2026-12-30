# Vývoj a ověření BitWave

[Dokumentace](README.md) · [Pracovní postup](../Workflow.md) · [Vydání](Vydani.md)

## Kde začít

| Oblast | Vstupní body |
| --- | --- |
| Klient a rozhraní egui | [main.rs](../src/main.rs), [app.rs](../src/app.rs), [obrazovky](../src/app/) |
| Místnosti a síť | [Model místnosti](../src/room.rs), [síť](../src/net.rs), [integrační testy](../src/network_tests/) |
| Místní data a protokoly | [Úložiště](../src/vault.rs), [soubory](../src/files.rs), [denní protokol](../src/journal.rs) |
| Hlas a sdílení | [Zvuk](../src/audio.rs), [zachycení](../src/screen.rs), [video](../src/video.rs), [nativní modul](../media/) |
| Spuštění a aktualizace | [Klient](../src/updates.rs), [spouštěč](../src/bin/bitwave-engine/), [vydavatel](../src/bin/bitwave-publisher.rs) |
| Web | [Samostatný Rust projekt](../web/README.md) |

## Sestavení klienta

Pracuj v PowerShellu 7.2 nebo novějším z kořene repozitáře. Potřebuješ Windows x64, Rust MSVC x64 s podporou edice 2024, Visual Studio Build Tools s C++, Windows SDK 10.0.26100 nebo novější, CMake a Git for Windows s Bash. Pokud CMake není v PATH, nastav `CMAKE` na úplnou cestu k `cmake.exe`.

```powershell
cargo build --release --locked --bins
./media/Build-Media.ps1 -Destination target/release/media -TestParser
./media/Verify-Kit.ps1 -Media target/release/media/BitWave.Media.dll
```

První příkaz sestaví klienta a pomocné programy. [Build-Media.ps1](../media/Build-Media.ps1) sestaví knihovnu videa. Při prvním běhu počítej se stažením podkladů pro [FFmpeg](../media/Build-FFmpeg.ps1), [libaom](../media/Build-Aom.ps1) a [libvpx](../media/Build-Vpx.ps1). [Verify-Kit.ps1](../media/Verify-Kit.ps1) kontroluje vztah knihovny a doprovodného archivu. Při chybě zastav daný postup a zkontroluj výstup neúspěšného kroku.

Vývojovou verzi spustíš přes `./target/release/bitwave.exe`. Pro pokusy s účtem nebo historií použij samostatný testovací profil Windows.

## Volba kontroly

Pro výběr podle změn otevři [automatické kontroly](testing/README.md). Příkaz `./tools/Verify-Project.ps1 -Scope Changed -PlanOnly` nejprve zobrazí plán. Pro konkrétní modul využij [kontext a předání](development/README.md).

Upravené chování nejprve otestuj samostatně. Příklady filtrů pro aktuální pracovní strom vycházejí z nahrávání (`src/network_tests/recording.rs`), členství (`src/network_tests/membership.rs`) a sluchátek (`src/app/voice/automatic.rs`).

```powershell
cargo test --release --locked --bin bitwave network_tests::recording::
cargo test --release --locked --bin bitwave network_tests::membership::
cargo test --release --locked --bin bitwave headphone_disconnect_
cargo test --release --locked --bin bitwave lowering_capacity_keeps_current_members_and_blocks_new_joins
```

Zkontroluj počet spuštěných a přeskočených testů. Pro širší změnu klienta spusť běžnou sadu a Clippy. Testy videa mohou vyžadovat kompatibilní grafiku a sestavenou knihovnu.

```powershell
cargo test --release --locked
cargo clippy --release --locked --all-targets -- -D warnings
```

- **Video** — podle scénáře spusť zvlášť `./tools/Video-Fixture.ps1 -Uhd`, `-Hdr` nebo `-DeviceLoss`. Pro reálnou síť použij [postup se dvěma počítači](Video-Trial.md). Uveď GPU, ovladač, režim a délku měření.
- **Web** — z kořene spusť `cargo test --locked --manifest-path web/Cargo.toml`. Pro místní náhled použij `cargo run --locked --manifest-path web/Cargo.toml` a otevři [127.0.0.1:4188](http://127.0.0.1:4188/).
- **Dokumentace** — ověř relativní odkazy včetně kotev, existenci souborů uvedených v příkazech a `git diff --check` pro upravené cesty. Nové soubory zkontroluj zvlášť. U kořenového README zkontroluj také [poznámky pro aktualizátor](Vydani.md#poznámky-pro-aktualizátor).

Testy označené `#[ignore]` vybírej jednotlivě podle předpokladů. Test skutečného zařízení, přenos přes veřejnou síť a měření na GPU uváděj odděleně od místních automatických testů.
