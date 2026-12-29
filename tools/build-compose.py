"""Reproduce the offline counts from UD Czech CAC r2.15, training split only."""
import collections
import hashlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
src = ROOT / "target/compose-0880/cs_cac-ud-train.conllu"
out = ROOT / "vendor/cs_CZ/cs_usage.tsv"
if hashlib.sha256(src.read_bytes()).hexdigest() != "e563aa056f9caf89969e135538e197d2937fcd7d97c1322b4c1a105c84d24de0":
    raise ValueError("Unexpected corpus or split")
counts = [collections.Counter() for _ in range(3)]
tail = []
through = 0
with src.open(encoding="utf-8") as lines:
    for line in lines:
        fields = line.rstrip().split("\t")
        if len(fields) != 10:
            tail.clear()
            through = 0
            continue
        token = fields[0]
        if "-" in token:
            # Keep one orthographic word for Czech contractions. UD lists
            # e.g. "aby" and "by" separately under the same surface token.
            through = int(token.split("-")[1])
        elif not token.isdecimal() or int(token) <= through:
            continue
        word = fields[1].lower()
        if not word.isalpha() or len(word)>30 or fields[3] in ("PROPN","SYM","X","NUM") or "Abbr=Yes" in fields[5]:
            tail.clear()
            continue
        tail = (tail + [word])[-3:]
        for n in range(1,len(tail)+1):
            counts[n-1][" ".join(tail[-n:])] += 1
assert "aby by" not in counts[1] and "kdyby by" not in counts[1]
with out.open("w",encoding="utf-8",newline="\n") as dest:
    for i, count in enumerate(counts):
        minimum = [1,3,3][i]
        items = sorted((s,n) for s,n in count.items() if n>=minimum and (i or len(s)>=3))
        for s,n in items:
            dest.write(f"{s}\t{n}\n")
        print(i+1, len(items))
print(out.stat().st_size)
