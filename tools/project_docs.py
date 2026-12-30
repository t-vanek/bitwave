"""Offline checks for the BitWave documentation conventions (Python 3.11+)."""
import argparse
import re
import sys
import tomllib
from pathlib import Path
from urllib.parse import unquote

ROOT = Path(__file__).resolve().parents[1]
MODULES = "audio video networking rooms storage updates ui web".split()
ROLES = "analytik architekt reviewer tester zapisovatel".split()
CARD = ("Metadata", "Cíl", "Výchozí stav", "Rozsah změny", "Mimo rozsah",
        "Kritéria přijetí", "Testovací scénáře", "Výsledek implementace",
        "Nezávislé review", "Ověření", "Aktualizovaná dokumentace")
HANDOFF = ("Dokončeno", "Rozpracováno", "Změněné soubory", "Provedené testy",
           "Neúspěšné kontroly", "Další krok", "Překážky")
STATES = {"backlog": ("Návrh", "Připraveno"), "active": ("Probíhá", "Ke kontrole", "Blokováno"),
          "completed": ("Hotovo",)}
REQUIRED = {
    "AGENTS.md": ("Kontext", "Provedení", "Předání"),
    "Workflow.md": ("Volba rolí", "Postup", "Jediný zdroj informace", "Kdy je hotovo"),
    "README.md": ("První spuštění", "Novinky"),
    "Architecture.md": ("Mapa modulů", "Rozhodnutí"),
    "CHANGELOG.md": ("Nevydáno",),
    "Project-state.md": ("Co se liší v pracovní kopii", "Co zůstává otevřené"),
    "Roadmap.md": (), "Tasks.md": (), "docs/README.md": (),
    "docs/development/README.md": (), "docs/testing/README.md": (), "docs/user/README.md": (),
    "tasks/Handoff.md": HANDOFF, "tasks/Task.md": CARD,
    **{f"docs/modules/{name}.md": ("Odpovědnost", "Vstupní body", "Rizika", "Ověření")
       for name in MODULES},
}
ADR = ("Kontext", "Rozhodnutí", "Alternativy", "Důvody", "Dopady", "Moduly", "Přehodnocení")
BUDGET = {"AGENTS.md": 800, "Workflow.md": 1000, "Project-state.md": 1200}


def read(path):
    return path.read_text(encoding="utf-8-sig")


def sections(text):
    return {name.strip(): body.strip() for name, body in
            re.findall(r"^## (.+?)\n(.*?)(?=^## |\Z)", text, re.M | re.S)}


def release_notes(data, version):
    start, end = b"<!-- release -->", b"<!-- /release -->"
    if data.count(start) != 1 or data.count(end) != 1:
        raise ValueError("README.md vyžaduje právě jeden pár značek release")
    left = data.index(start) + len(start)
    right = data.index(end)
    if right <= left or right + len(end) > 16384:
        raise ValueError("README.md má chybné pořadí značek nebo přesahuje 16 384 bajtů")
    notes = data[left:right].decode("utf-8").strip()
    if not notes or len(notes) > 1400:
        raise ValueError("Poznámky musí mít 1 až 1 400 znaků")
    if not re.match(r"BitWave " + re.escape(version) + r"(?=\s|$)", notes):
        raise ValueError("Verze v poznámkách neodpovídá Cargo.toml")
    return notes


def versions(root):
    version = tomllib.loads(read(root / "Cargo.toml"))["package"]["version"]
    packages = tomllib.loads(read(root / "Cargo.lock"))["package"]
    if not any(p["name"] == "bitwave" and p["version"] == version for p in packages):
        raise ValueError("Nesoulad Cargo.lock a Cargo.toml")
    data = (root / "README.md").read_bytes()
    release_notes(data, version)
    release_notes(data.replace(b"\r\n", b"\n").replace(b"\n", b"\r\n"), version)
    if f"Co platí pro {version}" not in sections(read(root / "Project-state.md")):
        raise ValueError("Zkontroluj verzi v Project-state.md")


def profiles(root):
    directory = root / ".codex/agents"
    names = set()
    for path in directory.glob("*.toml"):
        try:
            profile = tomllib.loads(read(path))
        except tomllib.TOMLDecodeError as exc:
            raise ValueError(f"{path.name} — neplatný TOML, {exc}") from exc
        for key in ("name", "description", "developer_instructions"):
            if not isinstance(profile.get(key), str) or not profile[key].strip():
                raise ValueError(f"{path.name} — chybí {key}")
        if profile["name"] != path.stem or profile["name"] in names:
            raise ValueError(f"{path.name} — nesouhlasí identifikátor profilu")
        names.add(profile["name"])
    if missing := set(ROLES) - names:
        raise ValueError(f"Chybí profily {sorted(missing)}")


def task_index(root):
    rows = {}
    dependencies = {}
    for directory in sorted((root / "tasks").glob("*/*")):
        if not directory.is_dir():
            continue
        path = directory / "Task.md"
        id_ = directory.name
        folder = directory.parent.name
        if not re.fullmatch(r"BW-\d{2,}", id_) or id_ in rows:
            raise ValueError(f"Neplatné nebo duplicitní ID {id_}")
        if not path.is_file():
            raise ValueError(f"{id_} — chybí Task.md")
        text = read(path)
        fields = sections(text)
        if not all(fields.get(key) for key in CARD):
            raise ValueError(f"{id_} — neúplná karta")
        heading = re.match(rf"# {id_} – (\S[^\n]*)", text)
        if not heading:
            raise ValueError(f"{id_} — nesouhlasí nadpis")
        title = heading[1]
        pairs = re.findall(r"^(.+?): (.+)$", fields["Metadata"], re.M)
        meta = dict(pairs)
        if len(pairs) != len(meta) or not all(meta.get(k, "").strip() for k in
                ("Stav", "Modul", "Priorita", "Riziko", "Závisí na")):
            raise ValueError(f"{id_} — neplatná metadata")
        if meta["Stav"] not in STATES.get(folder, ()) or not re.fullmatch(r"P[0-4]", meta["Priorita"]):
            raise ValueError(f"{id_} — zkontroluj stav, adresář a prioritu")
        if any(m.strip() not in MODULES for m in meta["Modul"].split(",")):
            raise ValueError(f"{id_} — neznámý modul")
        dependencies[id_] = set(re.findall(r"\bBW-\d+\b", meta["Závisí na"]))
        checks = re.findall(r"^[ \t]*(?:[-+*]|\d+[.)])[ \t]+\[([ xX])\][ \t]+\S",
                            fields["Kritéria přijetí"], re.M)
        if not checks:
            raise ValueError(f"{id_} — chybí kritéria přijetí")
        if folder != "backlog":
            handoff = path.with_name("Handoff.md")
            notes = sections(read(handoff)) if handoff.is_file() else {}
            if not all(notes.get(k) for k in HANDOFF):
                raise ValueError(f"{id_} — chybí úplné předání")
            if meta["Stav"] == "Blokováno" and "—" in (notes["Překážky"], notes["Další krok"]):
                raise ValueError(f"{id_} — doplň překážku a další krok")
        if folder == "completed" and (" " in checks or any(fields[k] == "—" for k in CARD[-4:])):
            raise ValueError(f"{id_} — chybí výsledek nebo splněná kritéria")
        if folder == "completed" and not re.match(
                r"^(?:PŘIJMOUT|NEVYŽADUJE SE) — \S", fields["Nezávislé review"]):
            raise ValueError(f"{id_} — chybí kladný verdikt review nebo zdůvodnění výjimky")
        link = path.relative_to(root).as_posix()
        rows[id_] = (f"## {id_}\n\n[{title}]({link}) · {meta['Priorita']} · "
                     f"{meta['Stav']} · {meta['Modul']}")
    for id_, deps in dependencies.items():
        if id_ in deps or deps - rows.keys():
            raise ValueError(f"{id_} — neplatná závislost")
    return "\n\n".join(rows.values())


def sync_tasks(root, write=False):
    index = root / "Tasks.md"
    current = read(index)
    start, end = "<!-- tasks -->", "<!-- /tasks -->"
    if current.count(start) != 1 or current.count(end) != 1 or current.index(end) < current.index(start):
        raise ValueError("Tasks.md — neplatné hranice indexu")
    expected = current.split(start)[0] + start + "\n\n" + task_index(root) + "\n\n" + end + current.split(end)[1]
    if current != expected:
        if not write:
            raise ValueError("Neaktuální Tasks.md — spusť ./tools/Update-Tasks.ps1")
        index.write_text(expected, encoding="utf-8")

def prose(text):
    # The project uses ATX headings, inline links and fenced code samples.
    return re.sub(r"(?ms)^ *(?:\x60{3}|~~~).*?^ *(?:\x60{3}|~~~) *$", "", text)


def anchors(text):
    result = set()
    for title in re.findall(r"^#{1,6}\s+(.+)$", prose(text), re.M):
        base = re.sub(r"[^\w -]", "", title.strip().lower()).replace(" ", "-")
        n, slug = 0, base
        while slug in result:
            n += 1
            slug = f"{base}-{n}"
        result.add(slug)
    return result


def links(root, path, text):
    for url in re.findall(r"\]\(([^)\n]+)\)", re.sub(r"\x60[^\x60\n]*\x60", "", prose(text))):
        if re.match(r"^(?:[a-z]+:|//)", url, re.I):
            continue
        name, _, fragment = unquote(url).partition("#")
        target = (path.parent / name).resolve() if name else path
        if not target.is_relative_to(root) or not target.exists():
            raise ValueError(f"{path.relative_to(root)} — chybí cíl {url}")
        if name:
            folder = path.parent
            for part in Path(name).parts:
                if part == "..":
                    folder = folder.parent
                else:
                    if part not in {item.name for item in folder.iterdir()}:
                        raise ValueError(f"{path.name} — zkontroluj velikost písmen v {url}")
                    folder /= part
        if fragment and target.suffix == ".md" and fragment not in anchors(read(target)):
            raise ValueError(f"{path.name} — chybí kotva {url}")
        yield url


def validate(root, history=False):
    pages = set(root.glob("*.md"))
    for directory in ("docs", "tasks"):
        for path in (root / directory).rglob("*.md"):
            if not history and re.match(r"docs/(archive/|overeni-|ui-review-|Compose-|mereni-)",
                                        path.relative_to(root).as_posix()):
                continue
            pages.add(path)
    errors = []
    count = 0
    for check in (versions, profiles, sync_tasks):
        try:
            check(root)
        except (ValueError, KeyError, OSError) as exc:
            errors.append(str(exc))
    for file in REQUIRED:
        if root / file not in pages:
            errors.append(f"Chybí {file}")
    for path in sorted(pages):
        name = path.relative_to(root).as_posix()
        try:
            text = read(path)
            required = ADR if name.startswith("docs/decisions/ADR-") else REQUIRED.get(name, ())
            fields = sections(text)
            for key in required:
                if not fields.get(key):
                    errors.append(f"{name} — chybí sekce {key}")
            limit = BUDGET.get(name)
            if name.startswith("docs/modules/"):
                limit = 1500
            elif name.startswith("tasks/active/"):
                limit = 500
            if limit and len(text) > 3 * limit:
                print(f"Upozornění — {name} překročil orientační rozpočet {limit} tokenů.")
            count += len(list(links(root, path, text)))
        except (ValueError, OSError) as exc:
            errors.append(str(exc))
    print(f"Dokumentace — {len(pages)} souborů, {count} místních odkazů, {len(errors)} chyb.")
    return errors


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--history", action="store_true")
    parser.add_argument("--sync-tasks", action="store_true")
    args = parser.parse_args()
    if args.sync_tasks:
        try:
            sync_tasks(ROOT, write=True)
        except (ValueError, OSError) as error:
            sys.exit(str(error))
    else:
        issues = validate(ROOT, args.history)
        for issue in issues:
            print(issue, file=sys.stderr)
        sys.exit(int(bool(issues)))
