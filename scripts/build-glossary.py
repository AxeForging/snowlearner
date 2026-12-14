#!/usr/bin/env python3
"""Builds decks/glossary/en.pt-BR.tsv, the offline word list (#463).

    python3 scripts/build-glossary.py <folder for the downloads>

Sources, all CC BY-SA (credits in decks/glossary/README.md):
- WikDict en-pt: what each English word means, best translation first.
- FrequencyWords (film and TV subtitles): which English words are common
  enough to keep, and which Portuguese words are European only. WikDict mixes
  both variants; a word seen far more often in Portugal's subtitles is dropped.

Never edit the output by hand: corrections go in en.pt-BR.curated.tsv.
"""

import re
import sqlite3
import sys
import urllib.request
from pathlib import Path

WIKDICT = "https://download.wikdict.com/dictionaries/sqlite/2/en-pt.sqlite3"
FREQUENCY = "https://raw.githubusercontent.com/hermitdave/FrequencyWords/master/content/2018"
OUT = Path(__file__).resolve().parent.parent / "decks/glossary/en.pt-BR.tsv"

# How many of the most common English words are looked up.
COMMON_WORDS = 50_000
# The words of an expression must all be this common.
COMMON_IN_EXPRESSION = 10_000
EXPRESSION_WORDS = 3
# The longest meaning, in characters.
MEANING_MAX = 40
# "working" is "funcional" to WikDict, but someone who hears it needs "trabalhar":
# an inflected form keeps an entry of its own only when many Wiktionaries agree
# on it. Measured: running 100, working 100, moving 112; feeling 127, meeting 142.
OWN_MEANING = 120
# A Portuguese word this many times more frequent in Portugal is European.
# Measured: facto 26, autocarro 32, comboio 8, desporto 23; cão 2, controle 0.3.
EUROPEAN_RATIO = 6.0
# Seen fewer times than this in Brazilian subtitles, a word is too rare to teach.
RARE = 20
# "testar", "pôr", "lembrar-se", "dar certo".
INFINITIVE = re.compile(r"\w*([aeio]r|pôr)(-se)?\b")
VULGAR = {"gozar", "mijar", "foder", "foda", "trepada", "porra", "merda", "bosta", "boceta", "colhões", "cagar", "puta", "buceta", "caralho", "baranga", "trepar", "cu", "cuzão", "boquete", "punheta",
          "bicha", "xana", "gala", "peido", "prepúcio"}
# European by sense, where the count of the word alone does not show it.
EUROPEAN = {"casa de banho", "bilhete de identidade", "leite gordo", "tela de arranque", "consola", "acelera", "propina"}
# A name of a person has no meaning to teach ("arnold" is not "Arnaldo"); a country has.
PERSON = re.compile(r"\b(given name|surname|family name|nickname|diminutive|biblical|bible|testament|book of)", re.I)
# Acronyms a Brazilian knows; any other is as foreign as the English one.
ACRONYMS = {"OK", "ONU", "OTAN", "PIB", "UTI", "QI", "EUA", "IA", "TPM", "FMI", "ONG", "DNA", "FBI", "CIA", "GPS", "CD",
            "DVD", "CEO", "VIP", "HIV", "NASA", "BBC", "RNA", "LED"}


def fetch(folder: Path, name: str, url: str) -> Path:
    path = folder / name
    if not path.exists():
        urllib.request.urlretrieve(url, path)
    return path


def counts(path: Path) -> dict[str, int]:
    rows = (line.split() for line in path.read_text(encoding="utf-8").splitlines())
    return {r[0]: int(r[1]) for r in rows if len(r) == 2}


def bases(word: str) -> list[str]:
    """What `word` may be the plural or the regular verb form of."""
    out = []
    if word.endswith("s") and not word.endswith("ss"):
        out += [word[:-1], word[:-2] if word.endswith("es") else "", word[:-3] + "y" if word.endswith("ies") else ""]
    if word.endswith("ied"):
        out.append(word[:-3] + "y")
    for ending in ("ed", "ing"):
        stem = word.removesuffix(ending)
        if stem != word:
            out += [stem, stem + "e", stem[:-1] if stem[-1:] == stem[-2:-1] else ""]
    return [b for b in out if len(b) > 2]


class Portuguese:
    def __init__(self, brazil: dict[str, int], portugal: dict[str, int]):
        self.brazil, self.portugal = brazil, portugal
        self.scale = sum(brazil.values()) / sum(portugal.values())

    def teaches(self, meaning: str) -> bool:
        """Whether a Brazilian learner reads `meaning` as everyday language."""
        if meaning in EUROPEAN or (meaning.isupper() and len(meaning) > 1 and meaning not in ACRONYMS):
            return False
        if len(meaning) > MEANING_MAX or not re.fullmatch(r"[^\W\d_]+(?:[ -][^\W\d_]+)*", meaning):
            return False
        for word in re.split(r"[ -]", meaning.lower()):
            seen = self.brazil.get(word, 0)
            if word in VULGAR or seen < RARE:
                return False
            if self.portugal.get(word, 0) * self.scale / seen >= EUROPEAN_RATIO:
                return False
        return True


def main() -> None:
    folder = Path(sys.argv[1])
    english = list(counts(fetch(folder, "en_50k.txt", f"{FREQUENCY}/en/en_50k.txt")))
    portuguese = Portuguese(
        counts(fetch(folder, "pt_br_full.txt", f"{FREQUENCY}/pt_br/pt_br_full.txt")),
        counts(fetch(folder, "pt_full.txt", f"{FREQUENCY}/pt/pt_full.txt")),
    )
    rank = {w: i for i, w in enumerate(english)}
    words, parts = set(english[:COMMON_WORDS]), set(english[:COMMON_IN_EXPRESSION])

    db = sqlite3.connect(fetch(folder, "en-pt.sqlite3", WIKDICT))
    rows = db.execute("SELECT written_rep, trans_list, max_score FROM simple_translation ORDER BY written_rep, max_score DESC")
    people = {
        written
        for written, sense in db.execute("SELECT written_rep, sense FROM translation WHERE lexentry LIKE '%Proper%'")
        if sense and PERSON.search(sense)
    }
    # What each word means as a verb: "tested" is "testar", though "test" is "teste".
    verbs: dict[str, str] = {}
    for written, translations in db.execute(
        "SELECT written_rep, trans_list FROM translation WHERE lexentry LIKE '%\\_\\_Verb\\_\\_%' ESCAPE '\\' "
        "ORDER BY written_rep, score DESC, importance DESC"
    ):
        infinitive = next((m for m in translations.split(" | ") if portuguese.teaches(m) and INFINITIVE.match(m)), None)
        if infinitive:
            verbs.setdefault(written, infinitive)
    found: dict[str, tuple[bool, str]] = {}
    for written, translations, score in rows:
        if written in people:
            continue
        word = written.lower()
        pieces = word.split(" ")
        common = word in words if len(pieces) == 1 else len(pieces) <= EXPRESSION_WORDS and parts.issuperset(pieces)
        # A score of 0 is a guess from a page about another form of the word.
        if not common or len(word) < 2 or not re.fullmatch(r"[a-z][a-z' -]*", word) or not score:
            continue
        if score < OWN_MEANING and any(rank.get(b, COMMON_WORDS) < rank.get(word, 0) for b in bases(word)):
            continue
        # One meaning a word, WikDict's best: a second one is for the curated list.
        meaning = next(filter(portuguese.teaches, translations.split(" | ")), None)
        # "polish" before "Polish": the common noun wins over the name.
        name = written != word
        if meaning and (word not in found or (found[word][0] and not name)):
            found[word] = (name, meaning)

    lines = ["# Generated by scripts/build-glossary.py (#463): never edit by hand. CC BY-SA, see README.md."]
    for word in sorted(found):
        meaning, verb = found[word][1], verbs.get(word)
        lines.append(f"{word}\t{meaning}" + (f"\t{verb}" if verb and verb != meaning and " " not in word else ""))
    OUT.write_text("\n".join(lines) + "\n", encoding="utf-8")
    single = sum(" " not in w for w in found)
    print(f"{len(found)} entries ({single} words, {len(found) - single} expressions), {OUT.stat().st_size} bytes")


if __name__ == "__main__":
    main()
