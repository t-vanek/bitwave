// Text on disk is untrusted. Only the exact public descriptions emitted by
// BitWave and the numeric fields of its two templates may be re-exported.
fn description(area: &str, text: &str) -> bool {
    let numeric = |s: &str| {
        !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && s.parse::<u64>().is_ok()
    };
    let text = if let Some((s, n)) = text.split_once(" (dalších ") {
        if !n.strip_suffix(" opakování)").is_some_and(numeric) {
            return false;
        }
        s
    } else {
        text
    };
    let text = if area == "Spuštění"
        && let Some((s, n)) = text.split_once(" (+")
    {
        if !n.strip_suffix(" ms)").is_some_and(numeric) {
            return false;
        }
        s
    } else {
        text
    };
    match area {
        "Spuštění" => matches!(
            text,
            "Automatický start do tray"
                | "Vstup do aplikace"
                | "Selhání inicializace okna"
                | "První snímek okna"
                | "Zkušební start selhal při kontrole profilu, síťové vrstvy nebo knihovny videa."
                | "Ukončení nebo předání běžící instanci"
                | "Vytvářím okno a DirectX 12"
                | "Chyba spuštění grafického rozhraní"
                | "Ukončení aplikace"
                | "Obnovuji grafické zařízení"
                | "Okno vytvořeno, načítám video a nastavení"
                | "Zachycena panika vlákna aplikace"
        ),
        "Síť" => matches!(
            text,
            "Obnovování spojení s místností"
                | "Ukončeno obnovování spojení"
                | "Chyba místní sítě"
                | "Navázáno spojení s místností"
                | "Síťová relace selhala"
                | "Spojení se síťovou vrstvou skončilo"
        ),
        "Zvuk" => matches!(
            text,
            "Připojeno ke zvuku místnosti"
                | "Připojení ke zvuku místnosti selhalo"
                | "Chyba zvuku hovoru"
                | "Chyba přehrávání zvuku přenosu"
                | "Odpojeno od zvuku místnosti"
        ),
        "Video a sdílení" => matches!(
            text,
            "Sdílení obrazovky skončilo"
                | "Sdílení obrazovky začalo"
                | "Změnil se zdroj sdílení obrazovky"
                | "Sdílení obrazovky selhalo"
                | "Při vykreslování bylo ztraceno zařízení DirectX 12"
                | "Ztráta GPU, uvolňuji video před novým vytvořením okna"
        ),
        "Chat a soubory" => matches!(
            text,
            "Operace chatu nebo přenosu souboru selhala"
                | "Odesílání příloh se zastavilo"
                | "Operace soukromého chatu selhala"
        ),
        "Úložiště" => matches!(
            text,
            "Uložení nastavení selhalo"
                | "Změřeno využití úložiště místnosti"
                | "Měření využití úložiště selhalo"
        ),
        "Zabezpečení" => matches!(
            text,
            "Nastavení zabezpečení uloženo"
                | "Neúspěšné ověření hesla"
                | "Uzamčeno při spuštění"
                | "Obnovení grafického zařízení"
                | "Odemčeno"
                | "Obnoveno spárování TPM a Windows Hello"
                | "Obnova přístupu místním heslem"
                | "Zabezpečení relace Windows"
                | "Ruční uzamčení"
                | "Uzamčeno po nečinnosti"
                | "Skrytí obnovovacího kódu"
                | "Skrytí do oznamovací oblasti"
                | "Změnit přístup do místnosti"
                | "Připravit šifrování dat"
                | "Zrušit plánované šifrování"
                | "Uložit zálohu identity"
                | "Obnovit identitu"
                | "Odstranit klíče identity"
                | "Odvolat zařízení"
                | "Exportovat zálohu místnosti"
                | "Ověřit zálohu místnosti"
                | "Obnovit místnost ze zálohy"
        ),
        "Aktualizace" => matches!(
            text,
            "Kontrola dokončena bez nové verze"
                | "Aktualizace ověřena a uložena"
                | "Dostupná nabídka nové verze"
                | "Kontrola aktualizací selhala"
                | "Obnovena předchozí verze"
                | "Zkušební spuštění"
                | "Start potvrzen"
                | "Nouzové spuštění"
                | "Opraveny soubory aplikace"
                | "Připraveno při příštím spuštění"
                | "Instalace při startu odmítnuta"
        ),
        "Pády a výjimky" => matches!(
            text,
            "Zachycena panika vlákna aplikace"
                | "Předchozí spuštění skončilo bez potvrzení o ukončení"
        ),
        "Výkon" => {
            if matches!(
                text,
                "Probíhá obnova grafického zařízení"
                    | "Podrobná diagnostika zastavena"
                    | "Zahájena podrobná diagnostika"
                    | "Podrobná diagnostika automaticky ukončena"
            ) {
                return true;
            }
            let Some(mut rest) = text.strip_prefix("Přenos · ") else {
                return false;
            };
            for sep in [
                "×",
                " · snímky ",
                " · přeskočeno ",
                " · fronta ",
                "/",
                " · ztráty ",
                " · RTT ",
                " ms",
            ] {
                let Some((value, tail)) = rest.split_once(sep) else {
                    return false;
                };
                if !numeric(value) {
                    return false;
                }
                rest = tail;
            }
            rest.is_empty()
        }
        _ => false,
    }
}

pub(super) fn validate(line: &str) -> Option<(chrono::NaiveDate, &str, &str)> {
    if line.len() >= 4096 {
        return None;
    }
    let mut fields = line.split('\t');
    let (stamp, level, area, version, id, msg) = (
        fields.next()?,
        fields.next()?,
        fields.next()?,
        fields.next()?,
        fields.next()?,
        fields.next()?,
    );
    if fields.next().is_some()
        || !matches!(level, "INFO" | "WARN" | "ERROR" | "DEBUG")
        || !description(area, msg)
    {
        return None;
    }
    let v = version.strip_prefix('v')?;
    if !v.bytes().all(|b| b.is_ascii_digit() || b == b'.') || semver::Version::parse(v).is_err() {
        return None;
    }
    let (pid, session) = id.strip_prefix("pid=")?.split_once('@')?;
    if !pid.bytes().all(|b| b.is_ascii_digit())
        || pid.parse::<u32>().ok()? == 0
        || session.len() != 13
        || chrono::NaiveDateTime::parse_from_str(session, "%y%m%d-%H%M%S").is_err()
    {
        return None;
    }
    if stamp.len() != 30 || !stamp.is_ascii() || stamp.bytes().any(|b| b.is_ascii_control()) {
        return None;
    }
    let ts = chrono::DateTime::parse_from_str(stamp, "%F %T%.3f %:z").ok()?;
    if ts.offset().local_minus_utc().abs() > 14 * 3600
        || ts.format("%F %T%.3f %:z").to_string() != stamp
    {
        return None;
    }
    Some((ts.date_naive(), level, area))
}
