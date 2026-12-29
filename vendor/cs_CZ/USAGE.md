# Czech word and sequence counts

cs89.idx, cs89.rep and cs89.ctx are aggregate lookup tables created by BitWave. Data-derived tables are shared under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). The original text collections are not distributed. See build-compose-089.py for the input hashes, token filtering, counts and binary encodings. Sources in addition to UD CAC below include

- Hermit Dave, [FrequencyWords, OpenSubtitles 2018 Czech full](https://github.com/hermitdave/FrequencyWords/blob/cdd980291e6cd9ab0e5b3b78b0fe1d1f64385c23/content/2018/cs/cs_full.txt), CC BY-SA 4.0.
- [GECCC, Czech corpus of grammatical error correction](https://github.com/ufal/GECCC), Náplava et al., CC BY-SA 4.0, data/train/sentence.gold and sentence.m2 only. The development and test sets are excluded.
- Tatoeba contributors (see cs89.authors), [Czech detailed sentences export](https://downloads.tatoeba.org/exports/per_language/ces/ces_sentences_detailed.tsv.bz2), [Tatoeba](https://tatoeba.org/en/downloads), [CC BY 2.0 FR](https://creativecommons.org/licenses/by/2.0/fr/). Only aggregate frequencies of short word sequences are retained.



cs_usage.tsv is derived from [UD Czech CAC r2.15](https://github.com/UniversalDependencies/UD_Czech-CAC/tree/r2.15), training split only. Authors and maintainers include Barbora Hladká and Daniel Zeman. See [the treebank and acknowledgements](https://universaldependencies.org/treebanks/cs_cac/). Data and derived counts are licensed under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).

Changes by BitWave include lowercasing, filtering non-words, proper names and abbreviations, and counting isolated words and repeated pairs and triples. The table contains aggregate counts, no BitWave conversations and no evaluation splits. To reproduce it, download cs_cac-ud-train.conllu from the pinned release to target/compose-0880 and run python tools/build-compose.py. The script checks the input digest.
