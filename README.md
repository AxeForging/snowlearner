Evidence for #560 (each fire person is heard as it lands). The recording is the output of the
app built from branch backlog/560-ember-land-sound (release, --no-default-features --features audio),
unmodified, running in a Debian container under Xvfb with a PulseAudio null sink; the sink's monitor
was recorded with parec. rec.sh is the script, app.log the app's own trace, an.py/wf.py the analysis.
The audio runs 1.945 s ahead of the app's log clock (measured on the first burst); wf.py applies it.
