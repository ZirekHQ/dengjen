# dengjen-tts-grpc tests

- `contract.rs` is a black-box suite. It launches the server binary that cargo builds for the test run and
  drives it with a tonic client.
- `tls.rs` is a black-box suite for the TLS configuration.
- `idle_connections.rs` is a black-box suite for connections that send no accepted request. It takes about
  35 seconds, because it waits for the server's real limit.
- `config_parsing.rs` is an in-process test of the library API.
- `../src/service_tests/` holds the in-process tests of the service, with its fake models and stores.
- `piper_token_ids.rs` pins the phoneme-to-token-ID encoding that every Piper voice loaded over gRPC uses.
- `coexist.rs` checks that `ort` and sherpa-onnx run in one process. It needs the `stt` feature and real models.
- `common/` holds the server harness and a loopback fixture HTTP server.

## Run the contract suite

```
DENGJEN_TEST_PIPER_VOICE=<path to a Piper model.onnx.json> \
DENGJEN_ESPEAKNG_DATA_DIRECTORY=<dir that holds espeak-ng-data, if phonemization fails> \
cargo test -p dengjen-tts-grpc --test contract --no-fail-fast
```

- Real-voice tests self-skip (and print `SKIP`) when `DENGJEN_TEST_PIPER_VOICE` is unset. If it is set and the voice does not load, they fail. A voice with eSpeak phonemes also needs the `espeak` feature.
- The suite makes no third-party network calls. Catalogue tests serve files from 127.0.0.1.
- All tokens are fake (`fake-test-token-0000-padding-0000`).

## Add a case

Add a `#[tokio::test]` to `contract.rs`. Start a server with `Server::start(&[("VAR", "value")])`, call it
through `client.rpc` with `client.req(message)`, and assert the exact code and message with `assert_status`.
Name the rule in the test name (`ruleNNN_...`).
