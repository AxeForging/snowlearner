# 002 — Real-life lessons, the fire mage fight, orb & black-hole pause

Status: implemented (requested live in chat, 2026-09-27). Builds on 001.

## Why
The MVP felt like a toy: phrases were Duolingo-style, one answer melted the whole
screen, and there was no way to tweak it while running (hotkeys didn't work on Wayland).

## What changed
1. **Lessons for real life** — decks carry `topic`, `level` (CEFR), a pt-BR `situation`,
   accepted variants (`accept`) and `tip`s; deck-level `[[tip]]`s (false friends,
   pronunciation traps for pt-BR speakers). 257 phrases per language ported from
   learn-lang-game (Lexicaster) by `scripts/port-lexicaster.mjs`, merged with the
   curated `decks/<lang>.toml` (work/remote meetings, travel, restaurant, health…).
2. **Practice modes** — new phrases: hear & repeat. Known phrases (2+ successes):
   recall from the pt-BR situation alone; a miss reveals the answer and retries as repeat.
3. **Retry tracking** — a phrase whose last attempt failed jumps the queue (never twice
   in a row) until you get it right; auto mode drops it back to repeat.
4. **Fair recognition** — each word may have 1 slip (3–6 letters) or 2 (7+), punctuation
   and accents ignored; pass when every word is heard, or when the phrase is very similar
   with ≥ 3/4 of the words. "I'm angry" never passes for "I'm hungry". A pre-A1 learner
   gets one more slip, only in words of 5+ letters (two slips turn "tea" into "see" and
   "wait" into "what"). In a short, polished or accepted answer, the words it shares with
   the phrase itself (`say`) must reach that 3/4 on their own — all of them when fewer than
   four — so "See for me please." never passes for "Tea." (#68). Those words get **no slip**
   at any level: each must be heard exactly (case, punctuation, accents and the deck
   language's sound folds aside). An answer form sharing no word with `say` ("Restroom?" for
   "Bathroom?") stands in for it and is held exact the same way. Whisper's slips are other
   real words, so a slip on the lesson's word taught the wrong one: in the learner's practice
   (2026-11-14 to 11-17) "bedroom" passed for "Bathroom?", "smile" for "Small." (twice),
   "heaven" for "Seven." and "eighty" for "Eight." — the last even without the beginner's
   slip. A right answer misheard this way gets the hinted second pass, which spelled the
   exact word in 13 of 16 misses (#80). The slips above still apply to the other words of a
   longer answer ("please" heard as "pleese"). When such a slip is refused, the caption
   names it under "Ouvi:": `Ouvi "eighty (80)" no lugar de "Eight"` — a number whisper
   wrote in digits is named as the word, so the learner sees another number, not a
   formatting slip. After any miss the phrase's tip shows too, and stays through the
   next tries until the phrase passes or the lesson moves on (#102).
5. **The fight** — the fire mage appears only during lessons, charges only while your voice
   is heard (an open mic in silence charges nothing, a pause holds it; shown only, #112),
   with a real flame on the staff that rises fast as you speak, holds and pulses while
   the answer is understood, goes out in smoke on a miss and becomes the fireball (#140),
   and a correct answer casts a fireball that melts only `melt_fraction` (12–25% by
   level). A miss fizzles and the frost mage fires back. 3 in a row call the sun
   (big melt, never everything; frost mage stunned; no snow falls under it, and the flakes
   still in the air melt into steam within 1.5 s, adding nothing to the pile, #171;
   on every other monitor too, with the same melt, the same steam and its own sun at
   the top, #188). 6 in a row (12, 18…) call a comet
   instead (#114): it falls on the frost mage (#135), melts 25% on impact and leaves
   4–6 little fire people (#139), thrown in arcs across the screen, one per slot of its width so
   the left, middle and right each get some (#172), with 24–30 burning chunks that bounce and
   fade; once landed they dash to the deepest, nearest snow arms flailing,
   then walk across it slowly digging a trench (at about a third of their dash, 9 px wide,
   #182: one pass takes a real layer, ~19 px of a pile at the ice line, not a film), then
   dash to the next patch (now and then a hop), from a
   budget of 37% of the snow left, for about 12 s; on bare ground they melt nothing. In all it never melts more
   than the sun; the frost mage is stunned as long. Daily goal + combo in the corner.
   A right answer's fireball sometimes bursts into fire people where it lands (#276):
   the choice is made when the fire mage releases the spell, so in flight it is the
   usual fireball of its tier. One cast in four, each rolled on its own dice with no
   rule of sequence (#276 reopened: blocking it under the stun the sun and the comet
   bring left a streak with no summon at all, 0 in 60 answers 8 s apart); only no
   snow, or more than 12 summoned fire people on screen, throw the fireball instead.
   Spark 3, fireball 4, blaze 6 fire people, thrown in arcs across the whole screen,
   one per slot of its width at a random spot inside it, so left, middle and right each
   get some (as the comet's, #172; they were kept within 60 px of the frost mage); they
   share exactly the melt the fireball would have made (`melt_fraction × power ×
   spell.melt()` of the snow at landing), spent in about 4 s, and run about 6 s. The
   glass thaws, the frost mage staggers and the warrior strikes as for a hit; the sound
   is its own lighter burst (`Sound::Summon`). The comet and the summon share one
   spawn/step/draw of fire people (`spawn_embers`, `step_embers`, `draw_embers`). Each
   fire person is heard as it touches the snow (#560): `step_embers` returns how many
   landed in the step (the comet keeps the count of its last step) and `Scene` queues one
   `Sound::EmberLand` for each through `Scene::sound`, so none is queued while the mic is
   open and the ones queued before it opened stay. It changes neither the melt nor the
   random stream; the tick plays 10 dB under the lesson voice (`effects::offset_db`).
   A cast that does not summon takes a form (#388, `scene::form::Form`), drawn on its own
   seeded stream at release, every cast on its own: the fireball 40%, a **fire pillar**
   (a crack glows under the frost mage, then a column rises from it), a **phoenix** (a fire
   bird on a high arc, diving on him), a **flame wave** (a flame skimming the snow, rearing
   up at the end) or a **meteor rain** (#397, #431: small burning rocks, 3/4/6 by tier and
   3/5/7 px across, falling one after another from above the scene, slanting in from the fire
   mage's side; many small rocks in turn, so it does not read as the
   comet's one great body) 15% each; overall the fireball 30%, fire people
   25%, each form 11.25%. Every
   form but the rain flies the fireball's flight to the same point and lands the same hit (melt,
   flash, `Sound::Impact`) at the same instant; what it leaves behind is gone within a second.
   The flame wave opens a **trench** as it runs (#561, `scene::wave::Trench`): a path behind it,
   starting 6 px behind the flame (it never sinks), at most 4 px deep (`TRENCH_DEPTH`), its
   edges ramping over 12 columns (0.33 px a column, under `slide::SLOPE`), and in all at most 40%
   (`TRENCH_SHARE`) of what the fireball would melt, measured when it is released. The path is
   a function of how far the flame has run, so a slow frame or a resize skips no column. The hit
   (still one `Sound::Impact` and one flash, at the fireball's instant) melts the rest, so the
   total is the fireball's. It makes no sound.
   The rain strikes rock by rock (#559, `scene::meteor::Rain`). The first one lands when the
   fireball would have, the others after it:

   | Strength | Rocks | Gap | First to last | Crater (radius × depth) |
   |---|---|---|---|---|
   | Spark | 3 | 0.35 s | 0.70 s | 16 × 6 px |
   | Fireball | 4 | 0.28 s | 0.84 s | 20 × 8 px |
   | Blaze | 6 | 0.20 s | 1.00 s | 24 × 10 px |

   Every rock but the last strikes a random column of its own slice of the scene's width, from
   the fire mage's side to the other, picked as it enters (0.5 s before it strikes) at least
   24 px from the frost mage and a crater's radius from the rock before, so two craters never add
   up to a slope that starts a slide; where a slice has no such column (a small window), the
   column farthest from him. The last one follows the frost mage until it
   strikes him. The first strike fixes the melt, what the fireball would melt at that instant, and
   each rock takes an equal share: its crater first, the rest evenly over the pile
   (`Snow::strike`; on bare ground, all of it evenly). The rocks before the last sound as
   `Sound::RockHit`, the Spark's short hit 4 dB under the last one, each with a small flash and a
   little steam; the last one is the usual `Sound::Impact` of its strength, and only with it the
   frost mage staggers and the warrior strikes. The form is drawn after the lesson decided when
   its result closes, so the lesson asks the scene when the last rock is due (`rain_left`) and
   keeps the result open until a second after it: at most 5.25 s with the answer played back
   (4.25 s for the other forms).
   New snow sticks less the deeper the pile (#170): at the ice line a cube, icicle or
   flake leaves only 35% of what it would on bare ground (`DEEP_PILE_SLOWDOWN`), so at
   Steady (one cube every 6 s) a clear screen took about 48 min to reach it
   and one right answer there kept it clear for about 11 min (it was 26 and 3.3).
   The pile grows only from snow you see land (#180): a cube leaves its own 36 px, an
   icicle 18, an owl's snowball 5, and a friend's spray one grain for each of its 30 flakes
   that comes back down on the pile (#216: it flies up, falls with gravity and settles like a
   sky flake, nothing under the sun; a flake off the screen leaves nothing). It snows like real snow, as hard as the commitment says
   and however buried the screen already is (`Pace::snowfall`, a share of a pool of one
   flake per 300 px): light at Chill, moderate at Steady, heavy at Committed and
   Relentless, in the ratio of real visibility classes (over 1 km, 0.5-1 km, under
   0.5 km: 1 : 2 : 4). The mage throws a cube every 30 / 15 / 6 / 3 s. Only the
   commitment's `Pace::settle_share` of whatever lands stays (#187: 0.5 / 0.5 / 0.8 /
   0.9; a flake stands for less snow, the snowfall looks the same), so on 480x270 a
   clear screen reaches the ice line in about 4 h at Chill, 2 h at Steady, 39 min at
   Committed and 26 min at Relentless, one right answer keeps it clear for about 75 /
   34 / 9 / 5 min, and the flakes lay 54-60% of the pile (45% at Relentless; measured
   with the falling spray, #216). Real snow piles up under 1 cm an hour (light) to
   10 cm in 12 h (heavy), about 0.1 px an hour at the scene's ~10 px per metre, so each
   flake stands for far more snow: the fill is time-compressed, the look is not. The
   wind is the same gentle breeze at every commitment (#499, `WIND` 20 ± `GUST` 12 px/s,
   ~2 m/s at ~10 px per metre). It used to grow with the commitment up to a blizzard of
   160 px/s (#183), and the learner could not read the text behind snow that fast: a harder
   commitment lays more snow, it never moves it faster. It holds a side for about five minutes and turns over in a few
   seconds (`WIND_TURN_S` 600), with gusts over 3-7 s. The snowfield goes on past the
   screen: a flake blown off one side comes back in on the other at the same height,
   so the flakes stay spread over
   the whole width and the fill times above hold.
   A peak stands at most 20% of the height over the pile's mean (`PEAK_OVER`), and what
   lands on one that tall goes to the nearest lower column, so the pile rises with every
   flake that settles (#499). Until then a peak stopped at 60% below the ice line and lost
   what fell on it: at 960x540 a drift stood still for 20 minutes while the mean crept from
   24% to 29% in 10.
   Past the ice line (a mean of 30% of the height, `ICE_LINE`) the pile goes on rising,
   keeping the line's 35% of what lands, until every column is at 85% of the screen's
   height (`SNOW_TOP`, #488; it used to stop at the line and ice over the top instead).
   What lands on a full column goes to the nearest one with room. Nothing sticks to the
   top or to the sides: the side walls used to freeze over from the line on, with snow that
   had not landed there, and the learner asked for none of it. Only the glass grows its ice
   crystals from the sides, from the line until the pile is a quarter of the way from there
   to the top (`Scene::glass_ice`, `GLASS_FULL_AT`); the orb's shell follows them. The freeze level is the
   pile alone: 0.6 at the line, 1 with the screen full (`Scene::freeze_level`), and the
   other monitors fill to the same height. Measured at 480x270, one seed, from a clear
   screen (`fill_times`):

   | Commitment | Ice line | Full screen |
   |---|---|---|
   | Chill | 245 min | 769 min |
   | Steady | 126 min | 361 min |
   | Committed | 38 min | 113 min |
   | Relentless | 26 min | 78 min |

   At 960x540 Committed fills in 92 to 95 min and Relentless in 64 (two and three seeds).
   The owl comes past the line too, until a peak reaches the
   height it flies at.
   The characters' size is `pixel_scale` (#181): 0, the default for new installs, picks
   it from the monitor's height (2 on 1080p, 3 on 1440p, 4 on 4K), so the characters fit
   inside the taskbar, as the learner chose; a set value wins. A config from before
   0.1.43 holds the old default 4 with no `config_version`: the first start after the
   update makes it 0 and writes `config_version = 1`, once (#204), so a 4 set after that
   stays. Any scene taller than
   480x270 keeps those fill times (`view_scale` = rows / 270): the flakes and the wind
   move as fast on screen, the pile settles `view_scale`² times as often, and a sky pool
   holds `1 + FINE_FLAKES · (1 - 1/view_scale²)` times more flakes at every commitment,
   because the cubes, icicles, snowballs and spray keep their size. What those lay depends on
   the commitment (`Pace::thrown_ratio` 0.84 / 0.74 / 0.7 / 1.22, measured at 480x270), so
   `flake_worth` makes up the rest with how much of the snowfall stays (#499): Relentless has
   no more flakes in the air than Committed. At 960x540 Steady freezes in about 2 h and Committed in 36-43 min.
   Where a fireball lands, a brief local dithered flash sized by the spell's tier
   (6/10/16 px, never the whole screen, melts nothing). When a phrase becomes known the
   fire mage flares (full flame and a ring of sparks) and the warrior cheers, once per
   phrase (#119).
6. **More frost mage** — asks the questions and taunts/groans in bubbles; summons
   friends early and often; icicle rain from the top of the screen. When you have been
   away (the idle nudge) and the pile is deep (`owl::PILE_LEVEL`), he rides a snowboard
   down it and taunts in two bubbles, "Que pista boa de esqui!" then "Estuda {língua},
   hein?" (#117). The warrior slides on skis and one ski run in three ends in a tumble.
   All of it is a show: no snow moves.
7. **Warrior vs mobs** — frost slimes/bats come from the edges; the warrior fights with his
   sword (bites chill him, wins warm him). A right answer finishes the mob in sword reach
   (#113); with none in reach and a bat the nearest mob, he draws a bow and an arrow
   flies an arc to the bat and brings it down (#118). While the bow is out the sword is
   put away; the bow, its drawn string and the nocked arrow point at the target, and the
   cut's trail and finishing arc burn in fire colors (#401). No snow moves. A frozen warrior
   is nobody's target: monsters keep their direction and leave by that side, with no death
   effect and no warmth. Slimes roll down steep snow by the characters' slide rules, and a
   run that would turn back ends instead (#489).
   **The duel** (#495, `scene/duel.rs`) — the warrior and the frost mage fight when they meet:
   with the truce over and both free, their centers within 60 px (`REACH`), it starts every time,
   with no extra draw. After 1.2 s of turning to each other, 2 or 3 exchanges (#599) of 2 or 3
   blows, one every 1.5 s, and at most 7 blows in all (three exchanges of three give one up). The
   last blow of an exchange is a knockdown: the one it lands on is thrown 16 px back
   (`duel::KNOCKDOWN`, the shared `Throw` of #598, two quarter turns onto his back), lies 1.2 s, is
   up at 1.5 s where he fell, and both take their stance again for 0.5 s, room from the edges
   included. Then one more blow, the winner's, throws the loser. A duel lasts 13.6 to 19.75 s
   (`LONGEST_S` = 20). Winner 50/50; the side of every other blow and who goes down in each exchange
   are drawn on their own, and only the last blow is the winner's, so nothing before it tells who
   wins. Mage: ice cube, gust, shell of ice (holds him 1 s). Warrior: arrow, cut, thrust. The loser
   flies 60-120 px away from the winner, lies there as long as a fall on skis (`TUMBLE_S`) and gets
   up, always on the stage: while they open they take room from its edges, and the throw stops at
   them. Then they part: the mage turns his back on the warrior, who walks 100 px (`PARTING`) the
   other way, inside the stage. Then a truce in which their **anger** builds (#600; before it, a
   fixed truce of 20 to 24 min, 8 to 12 before #599): it starts at 0 after each duel, fills in 25 min
   with no meeting (`FILL_S`) and each angry meeting adds 0.0015 (`MEETING`; 0.08 before #609, which
   lit 4 of the 5 segments about 4.5 min into the truce); full, the next meeting where both are free
   is a duel, under the conditions below. Time sets the pace: a truce's meetings add about 0.03, so
   the meter lights its 4th segment no sooner than 70% of the floor on the mean, on every commitment
   and screen size. No duel starts sooner than 20 min (`FLOOR_S`) after the previous one, so an hour
   holds at most three duels and never more than 60 s of fighting; until the floor is over and the
   anger full the anger shows at most 0.8 (`ALMOST`), the meter one segment short, so a full meter
   always means the next free meeting is a duel (#609: the anger now fills a few minutes after the
   floor). The
   first duel comes 2 to 4 min after the start, as before. In the truce they stop for 1.6 s and show
   their anger once each time they come near: a meter of 5 segments of 3x2 px in a dark frame, 4 px
   over the taller head, lit as far as the anger goes (any anger lights one), drawn only during that
   stop; and a red mark by each face that throbs in three sizes (3, 5 and 7 px, up to 9 at the top of
   a throb) as the anger passes 1/3 and 2/3. All of it 1-bit. At most 2 one-line bubbles a truce
   under the rule of #260 (only after 30 s away from mouse and keyboard), drawn from the 3 lines of
   the speaker for having won or lost the last duel (`Lines::MageRivalWon`, `MageRivalLost`,
   `WarriorRivalWon`, `WarriorRivalLost`); after a duel cut short, from the 3 of before
   (`Lines::MageRival`, `WarriorRival`).
   No duel starts in a lesson or within 60 s of one, with a monster out, under the sun, the comet or
   the stun, with either held, skiing, casting or down, or with the warrior frozen, at a campfire or
   below 0.6 of warmth. It is a show: it has its own dice (`Duel::rng`), so a scene without a duel is
   the same scene pixel by pixel; its ice never goes through `Scene::shatter`, so it lays no snow and
   douses no fire; the mage's timers run on, and what falls due waits for the end, as do new monsters
   and the arrow at the owl. The throw that waited is given its wait back (`Scene::throw_held`): the
   next one comes that much sooner, so a duel costs the pile none of his ice (#599). Losing costs the
   warrior 0.10 of warmth, a knockdown nothing, and a duel never takes him below 0.25. A lesson, the
   magic hand or a new screen size ends it in that frame with no winner, whoever was flying (thrown
   or knocked down) back on the snow before the fire mage picks his side; a pause holds it. The distances,
   lengths, truce, cost, exchanges, knockdown, parting, the 20 s cap, the 60 s an hour, and the
   anger's fill, step, floor, meter and mark are design judgment, with no source behind them.
   Simulated (`duel_rates`, the first hour of 200 scenes, #609: duels per hour as mean, min and max;
   seconds of fighting an hour as mean and max; angry meetings an hour as mean and max; seconds after a
   duel at which the meter lights 2, 3 and 4 segments, mean of every truce that got there):

   | Commitment | 480x270 | 960x540 | Fighting s/h (480x270, 960x540) | Angry meetings/h (480x270, 960x540) | Meter 2/3/4 segments (480x270, 960x540) | Mean pile against no duels |
   |---|---|---|---|---|---|---|
   | Chill | 3.0 (3-3) | 2.9 (2-3) | 52.0 (59.4), 49.5 (59.4) | 74.3 (88), 37.8 (54) | 289/575/860 s, 294/587/879 s | 0.0%, 0.0% |
   | Steady | 3.0 (3-3) | 2.8 (2-3) | 52.4 (59.4), 48.2 (59.4) | 82.4 (94), 38.7 (61) | 286/570/854 s, 293/585/876 s | -0.2%, 0.0% |
   | Committed | 3.0 (2-3) | 2.5 (2-3) | 51.2 (59.4), 42.8 (59.4) | 72.4 (86), 25.5 (38) | 286/571/856 s, 294/588/882 s | -0.3%, -0.1% |
   | Relentless | 2.8 (1-3) | 1.8 (1-3) | 47.8 (59.4), 31.5 (59.4) | 49.4 (65), 10.4 (25) | 289/578/867 s, 297/594/891 s | -0.5%, -0.1% |

   The 4th segment comes at 71 to 74% of the 1200 s floor; with 0.002 a meeting (100 scenes, two
   hours) it came at 838 s on 480x270 Steady, under 70%. No angry stop showed a full meter with no
   duel after it. With 0.08 a meeting (#600) the 4th segment came about 274 s into the truce on
   480x270 Chill (3 scenes), and the hour held 2.1 to 3.0 duels, 35.9 to 52.4 s of fighting and -0.6% to 0.0% of
   pile.

   With the floor at the 8 min #600 first asked for (60 scenes), the anger filled long before it on
   both sizes and the floor set most of the pace: 5.6 to 7.0 duels and 97 to 121 s of fighting an hour
   on 480x270, 2.4 to 5.3 and 42 to 93 s on 960x540. On 480x270 angry meetings are about 4 times
   the 19 an hour #556 counted, so with 0.08 a meeting they filled most of the anger (until #609).
   The standard error of the pile is at most 0.2%. Before #599 (duels of 5 to 8 s, truce of 8 to 12
   min) it was 5.2 to 5.9 duels and 46 to 52 s of fighting an hour on 480x270, up to 64 s in one hour,
   and -0.7% of pile at Relentless; without giving the throw its wait back, the longer duels took
   -0.84%. A truce from 6 min reached 8 duels in an hour on 480x270. With nobody practicing for 3 to 4 hours the warrior ends up frozen,
   and a frozen warrior does not fight: such an hour can have none.
8. **Control** — magic orb (overlay: its own draggable window; window mode: in-scene):
   click = practice, Ctrl+click = panel, right-click = pause. Panel window edits settings
   live and saves them. Pause = black hole: the frame trembles, then is warped into the
   orb; resuming spits it back out; the world is frozen meanwhile.
9. **Wayland hotkeys** — `snowlearner shortcuts install` registers GNOME custom shortcuts
   calling `say|summary|menu` (idempotent; `shortcuts remove`).

## Performance budget
Overlay at 30 fps, release build: ~4% of one core, ~140 MB RSS before the recognizer
loads (+~150 MB once whisper is used). Nothing runs while paused except the orb.

## Tests
Unit: deck merge/selection/levels, picker retry + modes, matcher slips/angry-vs-hungry,
lesson (recall reveal, variants, combo/sun, goal once, filters, live deck switch),
scene (fireball melts on impact only, sun not total, icicles, friends early, mobs fought,
pause swallows & restores, orb clicks), vortex warp, menu navigation/validity, GNOME
list merge. Binary tests unchanged; speech e2e unchanged.
CI is manual (`workflow_dispatch`) to save runner minutes.
