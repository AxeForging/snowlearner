Evidence for #600 (scripts/evidence.sh, release binary --no-default-features, built from 7024cc7).
duel.gif: evidence.sh duel 330 15 -> tally: duels 1 (warrior 1, mage 0), angry meetings 0
truce.gif: evidence.sh truce 90 15 -> tally: duels 0 (warrior 0, mage 0), angry meetings 1
truce-sheet.png: frames 12-56 step 4 of the truce scenario, cropped: meter 3 of 5 lit and the mark throbbing during the 1.6 s stop, gone after it
duel_rates-floor20.txt: cargo test --release --lib duel_rates -- --ignored --nocapture (200 scenes), FLOOR_S 20 min, ALMOST 0.8 (shipped)
duel_rates-floor8-issue.txt: the same with FLOOR_S 8 min and no cap (the issue's numbers), DUEL_SEEDS=60
