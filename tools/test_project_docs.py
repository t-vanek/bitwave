"""Regression tests. All mutations stay in disposable fixtures."""
import shutil
import tempfile
import unittest
from pathlib import Path

import project_docs as docs


class DocumentationTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.version = "1.2.3"
        self.start = b"<!-- release -->"
        self.end = b"<!-- /release -->"
        self.title = "BitWave 1.2.3 "

    def notes(self, data):
        return docs.release_notes(data, self.version)

    def test_exact_byte_boundary(self):
        data = self.start + self.title.encode() + self.end
        data = b" " * (16384 - len(data)) + data
        self.assertEqual(self.notes(data), self.title.strip())
        with self.assertRaises(ValueError):
            self.notes(b" " + data)

    def test_runes(self):
        text = self.title + "😀" * (1400 - len(self.title))
        self.assertEqual(self.notes(self.start + text.encode() + self.end), text)
        with self.assertRaises(ValueError):
            self.notes(self.start + text.encode() + b"!" + self.end)

    def test_missing_repeated_reversed_empty_or_wrong_version(self):
        a, b = self.start, self.end
        for data in [b"", a, b + a, a + b, a + a + b, a + b + b, a + b"BitWave 1.2.30" + b]:
            with self.subTest(data=data), self.assertRaises(ValueError):
                self.notes(data)

    def test_links_and_fences(self):
        page = self.root / "Test.md"
        page.write_text("# Přenos\n## Čas\n## Čas\n", encoding="utf-8")
        sample = "[A](Test.md#čas-1)\n~~~\n[B](missing.md)\n~~~\n"
        self.assertEqual(list(docs.links(self.root, page, sample)), ["Test.md#čas-1"])
        for url in ["#neexistuje", "test.md", "../Test.md", "unknown.md"]:
            with self.subTest(url=url), self.assertRaises(ValueError):
                list(docs.links(self.root, page, f"[X]({url})"))

    def test_agent_schema(self):
        folder = self.root / ".codex/agents"
        shutil.copytree(docs.ROOT / ".codex/agents", folder)
        docs.profiles(self.root)
        for text in ['x = [', 'name = "tester"', 'name = 1']:
            (folder / "tester.toml").write_text(text, encoding="utf-8")
            with self.assertRaises(ValueError):
                docs.profiles(self.root)

    def test_versions(self):
        for file in ("Cargo.toml", "Cargo.lock", "README.md", "Project-state.md"):
            shutil.copyfile(docs.ROOT / file, self.root / file)
        docs.versions(self.root)
        (self.root / "Cargo.lock").write_text('package = []', encoding="utf-8")
        with self.assertRaises(ValueError):
            docs.versions(self.root)

    def task(self):
        folder = self.root / "tasks/backlog/BW-06"
        folder.mkdir(parents=True)
        text = docs.read(docs.ROOT / "tasks/Task.md").replace("BW-00", "BW-06")
        (folder / "Task.md").write_text(text, encoding="utf-8")
        return folder

    def test_task_index_and_duplicate(self):
        folder = self.task()
        index = self.root / "Tasks.md"
        index.write_text("before\n<!-- tasks -->\n<!-- /tasks -->\nafter", encoding="utf-8")
        with self.assertRaises(ValueError):
            docs.sync_tasks(self.root)
        docs.sync_tasks(self.root, write=True)
        docs.sync_tasks(self.root)
        self.assertTrue(docs.read(index).endswith("after"))
        duplicate = self.root / "tasks/active/BW-06"
        shutil.copytree(folder, duplicate)
        copy = duplicate / "Task.md"
        copy.write_text(docs.read(copy).replace("Návrh", "Probíhá"), encoding="utf-8")
        shutil.copyfile(docs.ROOT / "tasks/Handoff.md", duplicate / "Handoff.md")
        with self.assertRaisesRegex(ValueError, "duplicitní"):
            docs.sync_tasks(self.root)

    def test_missing_card_or_mismatched_title(self):
        card = self.task() / "Task.md"
        card.write_text(docs.read(card).replace("# BW-06 – ", ""), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "nadpis"):
            docs.task_index(self.root)
        card.unlink()
        with self.assertRaisesRegex(ValueError, "chybí Task.md"):
            docs.task_index(self.root)

    def test_transition_requires_handoff_and_evidence(self):
        folder = self.task()
        card = folder / "Task.md"
        text = docs.read(card)
        active = self.root / "tasks/active/BW-06"
        active.parent.mkdir()
        folder.rename(active)
        card = active / "Task.md"
        card.write_text(text.replace("Návrh", "Probíhá"), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "předání"):
            docs.task_index(self.root)
        shutil.copyfile(docs.ROOT / "tasks/Handoff.md", active / "Handoff.md")
        self.assertIn("Probíhá", docs.task_index(self.root))
        card.write_text(text.replace("Návrh", "Blokováno"), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "překážku"):
            docs.task_index(self.root)
        closed = self.root / "tasks/completed/BW-06"
        closed.parent.mkdir()
        active.rename(closed)
        card = closed / "Task.md"
        text = text.replace("Návrh", "Hotovo")
        card.write_text(text, encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "výsledek"):
            docs.task_index(self.root)
        filled = text.replace("[ ]", "[x]").replace("\n—", "\nDoloženo.")
        for verdict in ("VRÁTIT", "NELZE OVĚŘIT", "NEVYŽADUJE SE"):
            card.write_text(filled.replace("Doloženo.", verdict), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "verdikt"):
                docs.task_index(self.root)
        card.write_text(filled.replace("review\n\nDoloženo.", "review\n\nPŘIJMOUT — ověřeno."),
                        encoding="utf-8")
        self.assertIn("Hotovo", docs.task_index(self.root))
        card.write_text(docs.read(card).replace("- [x]", "* [ ] chybí\n- [x]"), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "výsledek"):
            docs.task_index(self.root)


if __name__ == "__main__":
    unittest.main()
