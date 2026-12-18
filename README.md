# Evidence for #693: the Dialogues exercise

`dialogue.gif` is `scripts/evidence.sh dialogue dialogue.gif 400 15`, rendered by a Linux release binary
(`--no-default-features`) built from `backlog/693-dialogues-exercise` at 499fdc4. The scenario drives the real
lesson with `exercise = "dialogues"` and `dialogue_turns = 3`: one press, three interview questions, each asked by
itself after the previous result and answered right, then the closing line "Diálogo concluído: 3 de 3 certas."
The third right answer calls the sun.
