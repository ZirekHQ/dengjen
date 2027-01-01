# dengjen-speechd

Speech Dispatcher output module for the dengjen speech synthesis engine.

It builds `sd_dengjen`. Speech Dispatcher starts `sd_dengjen` as a child process and talks to it
over stdin and stdout. It speaks with any installed Piper voice, including Kurmanji.

Build, install and configure it with the Speech Dispatcher module guide in the documentation.

## Behaviour to know about

- The ONNX Runtime starts when Speech Dispatcher loads the module. If it cannot start, the module
  reports the reason and does not load.
- The module loads without installed voices. Install one with
  `dengjen voices install ku_TR-berfin_renas-medium`; the next message uses it without a restart.
- `DENGJEN_VOICES_DIR` names the voices directory. Without it, the module uses the dengjen
  directory in the user's data directory.
- A voice directory is used only when its name is a valid voice key, such as
  `ku_TR-berfin_renas-medium`. A name with a space or a line break is skipped.
- One message, or one block of settings, can hold 1 MiB. A longer message is reported as stopped.
- A message that fails partway is reported as stopped, and the reason goes to the module's log.

`tests/README.md` says how to run the tests.

## Support

This crate is part of [Zirek](https://github.com/ZirekHQ). 💖 [Support on Open Collective](https://opencollective.com/zirek)
