# dengjen-voice-loader

Loads a [dengjen](https://github.com/ZirekHQ/dengjen) voice by dispatching its config to the
matching model backend: Piper, Kokoro or MeloTTS.

```rust,no_run
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let model = dengjen_voice_loader::load_voice(Path::new("voice/config.json"))?;
    Ok(())
}
```

`load_voice` returns an error when the config cannot be read or parsed, when its `model_type` is
unknown or its backend feature is off, or when the backend fails to load the voice.
`load_piper_voice`, available with the `piper` feature, rejects every non-Piper voice.

## Features

| Feature | Backend | Default |
|---|---|---|
| `piper` | `dengjen-tts-piper` | yes |
| `kokoro` | `dengjen-tts-kokoro` | yes |
| `melotts` | `dengjen-tts-melotts` | yes |

Enable at least one of them. Phonemizer and execution-provider features belong to the backend
crates, so enable those there.
