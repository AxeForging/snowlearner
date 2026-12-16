# 008 — Lesson sets: your own lessons on any theme

Status: in progress (#617). Steps: #618 caps (done), #619 loading (this), #620 CLI and reload,
#621 the interviewing skill (MVP), #622 the New lessons card, #623 the panel row, #624 links.

## Why
The decks cover a fixed list of themes. A learner who wants the language of their own world
(their job, a hobby, a trip) had one way in, `decks/<language>.toml`, and it replaced the whole
built-in deck: the basics, the path and every curated theme went with it.

## What a set is
One TOML file in `<config>/decks/packs/<id>.toml`, written for one native and one learned
language, adding its lessons on top of the deck (built in or custom), under its own topic.
The learner sees them as "Minhas lições" / "My lessons"; the code calls them packs
(`src/learn/pack.rs`). Each lesson remembers the set it came from (`Phrase::set`).

```toml
[pack]
id = "sre-on-call"        # lowercase ASCII, digits, '-'; the file is <id>.toml
title = "Plantão de SRE"  # ≤ 32 characters
language = "en"
native = "pt-BR"
sources = []              # what the research used

[[phrase]]                # the deck's phrase fields; `level` is required
topic = "plantão de sre"  # ≤ 24 characters, never a built-in topic name (pt-BR or English)
level = "A2"
situation = "…"
say = "…"
meaning = "…"
```

## Refused or dropped
- **The set is refused** (not loaded, logged) when it cannot be shown right: it is not a set
  (bad TOML, an unknown field, no lessons); a bad `id` or a file named otherwise; a native the
  app does not speak, written for another native than the learner's, or teaching its own
  language; more than 120 lessons; a title or topic too long, or a built-in topic name; a lesson
  without `level`, past its level's hard caps (`learn/limits.rs`), with an `oversize` reason
  (built-in decks only, #628), or with letters the font cannot draw.
- **Only the lesson is dropped** (and reported) when the deck or an earlier set already teaches
  its `say` or asks its `ask`, when it repeats a lesson of its own set, or when a question item
  is past its level's question caps. So a release that grows the deck never makes a set vanish;
  for the same reason the hard caps only ever loosen. A release that brings a built-in topic of
  the set's name moves an installed set's lessons under its title (else its id), with a note;
  `pack check` still refuses that name, so new sets pick their own.
- A set with no pre-A1 lesson loads, with a note: a learner starting from zero gets none of it
  (the path never gives a beginner phrases first).
- A set for another learned language is left for that deck, without a note.
- Sets load in file-name order; a broken one never stops the deck or the other sets.

## From a link (#624)
`pack add <https-url>` downloads the set and then treats it like a file: the same check, the
same `--replace` rule, and the title, languages and lesson count shown before it is installed.
The text is data only. The download is refused when the link is not https (including any
redirect), redirects more than 3 times, is over 512 KB, or points to this machine or the local
network (localhost names; private, loopback, link-local, shared and unspecified addresses, IPv4
and IPv6, checked on what the name resolves to at every hop). The client resolves the name
again to connect, so a name that changes its answer in between is not caught. Debug builds
read `SNOWLEARNER_TEST_LOCAL_LINKS=1` so tests can serve a set locally; release builds ignore it.
