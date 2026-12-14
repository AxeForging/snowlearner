# Real-voice fixtures

Short answers from the decks spoken by a real voice, for the endpointer tests
(`src/speech/endpoint.rs`, #433). Raw PCM: mono, 16 kHz, signed 16-bit
little-endian, no header.

| File | Says |
|---|---|
| `fulltime.pcm` | Full-time. |
| `blocked.pcm` | I'm blocked. |
| `im_alex.pcm` | I'm Alex. |
| `terraform.pcm` | Terraform. |

Made with Kokoro (voice `am_michael`, 24 kHz WAV) and converted with
`ffmpeg -i in.wav -ar 16000 -ac 1 -f s16le out.pcm`. Play one back with
`ffplay -f s16le -ar 16000 -ac 1 fulltime.pcm`.
