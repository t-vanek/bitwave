"""Build the BitWave 0.89 static indices. Python 3, no downloads or private inputs."""
import bz2
from collections import Counter
import hashlib
from itertools import combinations
import math
from pathlib import Path
import re
import struct
import unicodedata

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'vendor/cs_CZ'
QA = ROOT / 'target/compose-0890'
def source(name, digest):
    file = QA / name
    if hashlib.sha256(file.read_bytes()).hexdigest().upper() != digest:
        raise ValueError(f'Unexpected revision of {name}')
    return file

full = source('full.txt', '3080CC08FEC2AFDDFDCEA07C0E80DE414AE7AD850FC6D646E43367B238004BB8')
gold = source('train.gold', '4C2850C4C8A58CD01C02E965D7EA12B5B153FCA23FE17CB201882683812D4988')
typos = source('train.m2', 'BBCE971C9636E6B7683B9F819D0355448FDA396C8CD34A7EE0EC5A0529BD9448')
talk = source('ces.tsv.bz2', '6DA04E10080EC18FAC5E824E0AA893F00BF033766BAC7E2525D8667F23F36E8D')
cac = source('../compose-0880/cs_cac-ud-train.conllu', 'E563AA056F9CAF89969E135538E197D2937FCD7D97C1322B4C1A105C84D24DE0')
letters = re.compile('[a-záčďéěíňóřšťúůýž]{1,25}')
def fold(word):
    return ''.join(c for c in unicodedata.normalize('NFD',word) if not unicodedata.combining(c))

def hash64(s):
    h = 14695981039346656037
    for b in s.encode('utf8'):
        h = ((h ^ b) * 1099511628211) & 0xffffffffffffffff
    return h

def sentences():
    for line in cac.open(encoding='utf8'):
        if line.startswith('# text = '):
            yield line[9:].strip()
    for line in gold.open(encoding='utf8'):
        yield line.split('\t',1)[0].strip()
    with bz2.open(talk,'rt',encoding='utf8') as f:
        for line in f:
            fields = line.rstrip('\n').split('\t')
            if len(fields) == 6 and fields[1] == 'ces':
                yield fields[2]

def segments():
    for sentence in sentences():
        if any(ch in sentence for ch in '@/#_\\='):
            continue
        chunk = []
        for i,w in enumerate(re.findall(r'\w+|[^\s\w]',sentence)):
            if not i and w.istitle():
                w = w.lower()
            if letters.fullmatch(w):
                chunk.append(w)
            elif chunk:
                yield chunk
                chunk = []
        if chunk:
            yield chunk

usage = Counter()
for s in segments():
    usage.update(s)
scores = {}
for line in full.open(encoding='utf8'):
    term, n = line.strip().rsplit(' ',1)
    if letters.fullmatch(term) and int(n) >= 2:
        scores[term] = int(n)
for w,n in usage.items():
    if n >= 2 or w in scores:
        scores[w] = scores.get(w,0) + min(n,1000)*30
# A compact three-level prefix trie, with a contiguous frequency-ranked leaf.
popular = sorted(scores,key=lambda w:(-scores[w],w))[:520000]
ids = {w:i for i,w in enumerate(popular)}
def branch(s):
    return sum((ord(ch)-96)*mul for ch,mul in zip(s,(729,27,1)))
bins = [[] for _ in range(27**3)]
deletes = [[] for _ in range(1<<18)]
offsets = bytearray()
text = bytearray()
for i,w in enumerate(popular):
    freq = min(255,round(10*math.log2(1+scores[w])))
    offsets.extend(struct.pack('<I', len(text) | (freq<<24)))
    text.extend(w.encode('utf8'))
    f = fold(w)
    bins[branch(f)].append(i)
    if 3 <= len(f) <= 22 and i < 145000:
        p = f[:7]
        keys = {p, *(p[:j]+p[j+1:] for j in range(len(p)))}
        if i < 45000 and len(p) >= 5:
            keys.update(p[:a]+p[a+1:b]+p[b+1:] for a,b in combinations(range(len(p)),2))
        for bucket in sorted({hash64(k)&(len(deletes)-1) for k in keys}):
            deletes[bucket].append(i)
assert len(text)<(1<<24)
offsets.extend(struct.pack('<I',len(text)))
def packed(blocks):
    index = bytearray()
    payload = bytearray()
    for values in blocks:
        index.extend(struct.pack('<I',len(payload)))
        for v in values:
            payload.extend(v.to_bytes(3,'little'))
    index.extend(struct.pack('<I',len(payload)))
    return index+payload

with (OUT/'cs89.idx').open('wb') as out:
    sections = (offsets,text,packed(bins),packed(deletes))
    out.write(struct.pack('<4I',*(len(s) for s in sections)))
    for block in sections:
        out.write(block)
print('forms',len(ids),'bytes',[len(s) for s in sections],flush=True)
del bins,deletes,sections,offsets,text,scores
# Rank-only evidence for rare continuations, repeated sequences for new words.
# Each record contains context hash and the ID/count of one following word.
chunks = [[ids.get(w,-1) for w in s] for s in segments() if len(s)>1]
with (OUT/'cs89.ctx').open('wb') as out:
    blocks = []
    for size, limit in [(2,500000),(3,250000),(4,100000),(5,30000)]:
        cnt = Counter()
        for row in chunks:
            for j in range(len(row)-size+1):
                key = tuple(row[j:j+size])
                if -1 not in key:
                    cnt[key] += 1
        records = []
        for key,n in cnt.most_common(limit):
            h = hash64(' '.join(popular[v] for v in key[:-1]))
            records.append((h, -min(n,4095),key[-1]))
        records.sort()
        blocks.append(b''.join(struct.pack('<QI',h,w|(-n<<20)) for h,n,w in records))
        print(size,len(records),'repeated',sum(n<-1 for _,n,w in records),flush=True)
        del cnt,records
    out.write(struct.pack('<4I',*(len(b) for b in blocks)))
    for block in blocks:
        out.write(block)
# Repeated single-word editorial corrections from training annotations only.
changes = Counter()
for line in typos.open(encoding='utf8'):
    if line.startswith('S '):
        src=line[2:].split()
    if not line.startswith('A '):
        continue
    f = line[2:].strip().split('|||')
    if f[1]!='R:SPELL' or f[-1]!='0':
        continue
    a,b=map(int,f[0].split())
    if a<0 or b!=a+1 or a>=len(src):
        continue
    x,y=src[a].lower(),f[2].lower()
    if letters.fullmatch(x) and y in ids and x!=y and len(x)>=3:
        changes[x,y]+=1
with (OUT/'cs89.rep').open('w',encoding='utf8',newline='\n') as out:
    for (a,b),n in sorted(changes.items()):
        if n>=2:
            out.write(f'{a}\t{b}\t{n}\n')
with bz2.open(talk,'rt',encoding='utf8') as f:
    users=sorted({line.split('\t')[3] for line in f if line.count('\t')==5})
(OUT/'cs89.authors').write_text(', '.join(users)+'\n',encoding='utf8',newline='\n')
