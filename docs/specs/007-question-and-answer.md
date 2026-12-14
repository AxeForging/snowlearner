# 007 — Question and answer, with spaced reinforcement

Status: implemented (#220, requested by the learner on 2026-11-27). Builds on 002 (lessons,
tiers, the fight) and 005 (the path).

## Why
Every lesson asked the learner to *say* a phrase: heard first (repeat) or from the pt-BR
situation (recall). Real conversation goes the other way: someone asks you something in the
language and you answer. The learner also asked for reinforcement "like Anki": a missed
question, or one still to improve, comes back; won questions become small conquests, so
progress is visible. Before this, a phrase was "known" after 2 successes, forever, with no
spacing in time (`learn/path.rs`, `001` left spaced repetition out).

## What changed
1. **The exercise** — `exercise = "phrases" | "questions"` (config and panel, "Exercício").
   `phrases` is the game as before. `questions` asks only phrases that carry an `ask`, within
   the chosen topics and `max_level`, in `learn/path.rs` order.
2. **Deck fields** — `ask` is the question someone in the situation says, in the target
   language, never translated, unique within a deck. `family` (lowercase ASCII) ties one
   situation's rungs across levels: one topic, one phrase per level, no gap. In a cue, `{?}`
   plays the `ask`; a phrase with an `ask` and no cue gets `situation {?} Diga: {}`. The
   interview cues now play their question through `{?}`, not a second copy. `former_asks`
   lists the wordings an `ask` shipped with before (#331): never shown or spoken, each belongs
   to one question and is never a current `ask` (deck test).
3. **What is spoken and shown** — only the language: the question, and in the first boxes the
   answer to repeat. Up to A1 the question is also written; from A2 it is only heard until the
   learner answers. After a miss the caption shows the situation (pt-BR), the question, the
   answer and its meaning, and the retry is a repeat, as recall already did. A pre-A1
   learner answering from memory also reads the situation (pt-BR) above the question, never
   the answer or its meaning: many pre-A1 answers are facts the situation sets (#312).
   The question and the answer each start their own line, at every level (#323). At pre-A1
   every question screen (repeat, recall, the reveal after a miss, the one after a pass)
   reads: the situation, then "Pergunta:" and the question in its own colour, never
   underlined, then "Diga:" and the answer, underlined (underlined is what the learner says),
   then its meaning. No other answer tier is shown there; saying one still counts and the
   "heard" line shows it. The part being read aloud lights the piece that shows it, not the
   situation above it.
4. **Boxes** (`learn/schedule.rs`, pure, rebuilt from the history on every pick):
   - boxes 0-5, `BOX_DAYS = [0, 0, 1, 3, 7, 21]`: box 0 never asked, box 1 back the same day,
     box 5 conquered and still back every 21 days;
   - **clean** (right on the first try, at the tier `answer` asks, `all` = complete; from box 2
     it must be recalled): up one box. **improve** (a later try, a shorter tier, or repeated
     where it had to be recalled): same box, same gap. **miss** (every try failed, or the
     learner left after a miss): down one box, never below 1, back first;
   - answering before it is due is extra practice: a clean answer then keeps the box;
   - order: missed, then due (lower box, then the longest unseen), then new ones, then extra
     practice on the one seen longest ago; never the same question twice in a row. "Longest"
     counts answers, not days, so a day's extra practice goes round every question met (#311). New ones
     open while fewer than `LEARNING_SLOTS` (4) sit in boxes 1-2, at most `NEW_PER_DAY` (5) a
     day. A new question stays in boxes 1-2 until the next day, so in one day the 4 slots are
     the tighter limit.
   - `practice = auto`: boxes 0-1 repeat, box 2 and up recall; `repeat` always repeats (so a
     question stops at box 2); `recall` always recalls. A pre-A1 learner always hears the
     answer first only in boxes 0-1, so their questions can climb.
5. **What the learner sees** — after a question: "caixa 2 → 3 · volta em 3 dias"; reaching box
   5: "Conquistada! <question>"; the first question after starting or changing the exercise:
   "Hoje: N para revisar, M novas". None of it melts snow: melting stays in the answer's
   spell (`celebrate`), and a conquest counts once toward the sun and the comet like any
   right answer.
6. **History** — `attempts` gains `exercise`, `ask`, `tier`, `try_number`, `mode`, added with
   defaults when an older history opens. Question answers still count for their phrase
   (`stats` by `say`), so a phrase answered as a question also climbs the path. A question's
   box is rebuilt from the answers under its current `ask` and its `former_asks`, so rewording
   a question keeps its progress (#331, `schedule::current_asks`).
7. **First content** (English for pt-BR speakers, reviewed by `language-teacher`, interview
   drafted by `job-interviewer`): four `restaurante` families (`restaurant-drink`,
   `restaurant-table`, `restaurant-order`, `restaurant-meal-end`) and four `entrevista`
   families (`interview-location`, `interview-intro`, `interview-role`,
   `interview-experience`), each PRE-A1 → B1. Every interview item has an `ask`. PRE-A1
   questions are choices that contain the answer ("Fries or salad?"), yes/no about the moment
   ("Can you hear me?") or a personal detail ("Where are you from?").

8. **Moving up a level** (#224, asked by the learner on 2026-11-27) — `schedule::level_up`
   measures the questions at `max_level` within the chosen topics: with 6 or more, at least
   80% in box 3 or higher; with fewer (pre-A1 has 4 per topic), all of them; and every topic
   with a question at that level has one there. Box 3 means answered clean on two separate
   days. The game **asks, never moves**:
   - after a right answer to a question, at most once a day (`level_up_offered_day` in the
     history's `meta`), a toast ("Você reforçou bem o pré-A1! Quer subir para A1? Veja no
     painel.") and the warrior saying what changes: leaving pre-A1 the voice gets a little
     faster (`target_speed`), at A2 the question is only heard, at B1 the answers get longer;
   - the panel's JOGO tab shows "Subir de nível?" in the status line's place while it holds;
     ← → pick "sim → A1" or "agora não", Enter (or a click on one) confirms. Yes is the level
     row's own change (saved and applied as usual); "agora não" keeps the offer away for
     7 days at that level (`level_up_declined` = "<day> <level>");
   - lower-level questions keep their boxes and stay in rotation (the level is a ceiling);
     nothing is offered at B1 or above, and the offer melts nothing.

9. **A family's next rung first** (#225) — among new questions, one whose family's rung one
   level below is reinforced (box 3, `REINFORCED_BOX`, the same mark moving up uses) opens
   before the others; otherwise path order. "Water." reinforced brings "Just water, please."
   next. It changes only which new question opens: misses and due reviews still come first,
   the slot and daily limits still hold, and `max_level` still caps the rungs.

10. **Shopping, travel and first contact** (#226, written and reviewed by `language-teacher`):
    `compras` (`shopping-help`, `shopping-bag`, `shopping-pay`, `shopping-fit`), `viagem`
    (`travel-immigration`, `travel-seat`, `travel-hotel`, `travel-taxi`) and `primeiros
    contatos` (`first-home`, `first-goodbye`, `first-meet`), each PRE-A1 → B1: 28 new items
    and 16 existing ones that gained a question (no `say` changed, so no progress resets).
    `Card.`, `Aisle.` and `Downtown.` moved from A1 to pre-A1 (one word the question
    offers, like `Fries.`), and `Yes.` (a hotel reservation) moved from `primeiros contatos`
    to `viagem`. `primeiros contatos` gets its first curated A1 items.

11. **Spanish and Portuguese** (#227, written and reviewed by `language-teacher`): `restaurante`
    in both, four families each (`restaurant-drink`, `restaurant-table`, `restaurant-order`,
    `restaurant-meal-end`), PRE-A1 → B1. Spanish is Latin American, as the deck already was
    ("jugo", "manejar"), with **usted** both ways ("¿Qué va a pedir?"); its 8 new phrases and
    the 4 whose situation changed have their `decks/i18n/es.en` entries, and a test now fails
    when a Spanish question has no English translation (it used to be dropped silently).
    Portuguese is everyday Brazilian ("a gente", "pra"), written for English speakers.
12. **Conquests in PROGRESSO** (#228) — in the question exercise, `progress --print` adds
    "Perguntas por tema:", and each topic shows its questions conquered (box 5) and in review
    (boxes 3-4) out of its total. The panel tab adds one line with the totals and a bar per
    topic: green is conquered, yellow is in review, and the number is conquered/total. The
    topics that do not fit above the footer are counted as "+N temas". The boxes are rebuilt
    from the history, as the lesson does. In the phrase exercise nothing changes.
13. **Practice streak** (#229, spec 006 R13) — `learn/streak.rs` counts the local days in a
    row with a right answer in the language being learned, from `History::success_days`. It
    ends today, or yesterday while today has none yet, so it stays alive until midnight.
    PROGRESSO shows "Sequência: 3 dias" under the stages and in `progress --print`, with
    "· pratique hoje" while today is still missing; the HUD corner adds "· 3 dias". Nothing
    is shown at 0. The right-answer "streak" of the sun and comet (#115) is a different count.

14. **More interview questions** (#267, asked by the learner on 2026-11-30): a pre-A1 learner
    who picks only `entrevista` had 4 questions. 39 new items, drafted by `job-interviewer` and
    reviewed by `language-teacher`, bring it to 19 at pre-A1, 22 at A1 and 23 at A2. Thirteen new
    families climb pre-A1 → A2 (`interview-screen`, `-greeting`, `-english`, `-remote`,
    `-contract`, `-system`, `-cloud`, `-pipeline`, `-availability`, `-closing`, `-schedule`,
    `-git`, `-terraform`), and `interview-pay` runs A1 → A2. Six existing items only gained a
    `family`; no `say` changed, so no progress resets. No answer needs the learner's name: the
    matcher compares words, and personal answers are still out of scope. With more than six
    pre-A1 questions, moving up asks 80% of them in box 3 (item 8), so the learner stays longer
    on the level they chose to practice.

15. **Question and answer length per level** (#322, asked by the learner on 2026-12-03: "a
    beginner gets small questions and even smaller answers, growing with time"). A question
    item's `ask`, `say`, `short` and `polished` have at most these words (whitespace tokens);
    `accept` is not capped, so a longer answer the learner already says still passes:

    | Level | ask | say | short | polished |
    |---|---|---|---|---|
    | PRE-A1 | 5 | 3 | 2 | 5 |
    | A1 | 6 | 5 | 3 | 8 |
    | A2 | 8 | 8 | 5 | 12 |
    | B1 | 10 | 12 | 8 | 15 |

    Every column grows with the level; a short answer is no longer than the complete one a
    level below, and a polished one no longer than the complete one a level above. The shape
    climbs too, checked by `language-teacher` in review rather than by a test: pre-A1 asks one
    clause about the learner (yes/no, a choice holding the answer, a personal detail), A1 adds
    the past simple and direct work questions, A2 routines, plans and "because", B1 a prepared
    interview. 52 English items and 5 Spanish/Portuguese items were rewritten; none moved level.
    Every old `say`, `short` and `polished` that changed is in `accept`. The repair items
    (`interview-repeat`) now break off mid-sentence ("So, tell me about your..."), with a
    situation where the line fails, so even a read question cannot be answered. Boxes are kept
    by `ask` and path progress by `say`: 26 asks and 18 says (15 English) changed, so those restart; at
    pre-A1 only 3 asks ("So, tell me about your...", "Basic, intermediate or advanced?", "Do you
    have the link?") and no `say`.

16. **The learner's name** (#340, asked by the learner on 2026-12-05: "Hello Diego"). The
    config key `learner_name` (panel: JOGO → *Nome*) holds a first name of up to 24
    characters the pixel font draws. On a start with no name and `learner_name_asked` still
    false, the panel opens on that field once; Enter saves it, Esc skips it for good. A deck
    text may say `{name}` (`Deck::with_learner_name`, applied wherever the learner's deck
    loads: the lesson, `progress`, the panel counts); any other `{…}` outside a cue fails the
    deck, and so does an answer that is only the name. The name's words are never scored:
    they leave the answers and what was heard before matching, the miss feedback never marks
    them, and they are in the whisper hint. Without a name, the phrases with `{name}` are left
    out. Boxes and path progress keep the filled text, so changing the name restarts those
    items. Two pre-A1 interview items (no family: `interview-greeting` and `interview-intro`
    already have that rung): "Hello, {name}." → "Hi." on the video call, and "What's your
    name?" → "I'm {name}." at the reception on interview day.
    The phone screening "Hi, is this Alex?" keeps its fixed name.

## Not in this change
More topics (`trabalho`, `tecnologia` and the rest; other topics in Spanish and Portuguese),
the top-bar widget (rest of 006), personal answers from settings beyond the name.

## Sources and judgment
The growing gaps follow Cepeda et al. 2006 (the best gap grows with how long you must
remember); conquered questions keep coming back because retrieval practice is what keeps
them (Karpicke & Roediger 2008). The intervals, `NEW_PER_DAY`, the grades and the level-up
thresholds (6, 80%, box 3, 7 days) are the game designer's judgment. Word and grammar levels were not checked against the English Vocabulary
or Grammar Profile (not reachable by automated clients); they rest on comparable deck items
and the CEFR Companion Volume (2018) descriptors the language teacher quoted.

## Tests
Schedule (box moves, intervals, extra practice, pick order, daily and slot limits, modes,
the level-up condition: share, every topic, fewer than six, current level only, B1 top; a
family's next rung first, still within the slot and daily limits, and in the English deck),
history (columns kept, migration of an old file), deck (`{?}`, unique asks, families, three
families in each of the five question topics and in Spanish and Portuguese restaurant, every
Spanish question translated for English speakers, interview cues, question and answer length
within the level's caps and the caps growing with the level), lesson (only questions, only
the language spoken, box footer, miss reveal, pre-A1 recall from box 2, the pre-A1 screen lines and labels on repeat, recall, miss and pass, no answer tiers at pre-A1, the spoken part lit on its own piece, written up to A1, conquest melts no more,
no question in the filters; the level-up offer once a day, 7 days after "not now", melting
nothing, lower boxes kept), panel (the offer row in the status line's place, yes as a level
change, not now changing nothing, clicks; the question boxes in PROGRESSO fit above the
footer in both languages, with the streak line), progress (counts per topic match the boxes
rebuilt from a log; the streak line and its "practice today"), streak (none, today, alive
from yesterday, a missed day, repeats; history: other languages and misses ignored), HUD
(the streak in the corner),
matcher ("I live in Canada" never passes for "I live in
Brazil."), the name (filled everywhere, left out without one, unknown placeholders and a
name-only answer rejected, a misheard name passing, the hint holding it, asked once in the
panel), binary (`exercise = "questions"` accepted; an old history still counts; `progress --print`
shows the conquered questions of a seeded history, only in the question exercise; it shows
the streak of a seeded history, alive from yesterday and two days once today has a right answer).
