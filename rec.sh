#!/bin/bash
# Real app under Xvfb, effects through a PulseAudio null sink, the sink's monitor recorded.
export HOME=/tmp/h XDG_RUNTIME_DIR=/tmp/x SNOWLEARNER_HOME=/tmp/sl DISPLAY=:7
mkdir -p $HOME $XDG_RUNTIME_DIR $SNOWLEARNER_HOME/config; chmod 700 $XDG_RUNTIME_DIR
pulseaudio --daemonize=yes --exit-idle-time=-1 --log-target=stderr -n \
  -L "module-native-protocol-unix" -L "module-null-sink sink_name=out rate=48000" 2>/out/pulse.log
sleep 1; pactl info | grep -i "default sink"
printf 'pcm.!default { type pulse }\nctl.!default { type pulse }\n' > $HOME/.asoundrc
Xvfb :7 -screen 0 1000x700x24 >/dev/null 2>&1 & sleep 1
B=/bin2/snowlearner
cat > $SNOWLEARNER_HOME/config/config.toml <<C
mode = "window"
answer = "polished"
learner_name_asked = true
C
date +%s.%N > /out/rec.start
parec -d out.monitor --format=s16le --rate=48000 --channels=1 --latency-msec=10 --raw > /out/rec.raw & P=$!
$B run > /out/app.log 2>&1 & A=$!
sleep 4
for i in $(seq 1 ${N:-120}); do
  $B say; sleep 1.6; $B say; sleep 6
  s=$(grep -c "playing the .* summon" /out/app.log); c=$(grep -c "playing the comet impact" /out/app.log)
  [ "$s" -ge 1 ] && [ "$c" -ge 1 ] && break
done
sleep 4; $B quit; sleep 1; kill $P; kill $A 2>/dev/null
echo "answers: $i, summons: $s, comets: $c"; grep -c "fire person landed" /out/app.log
chown -R 1000:1000 /out
