package io.github.zirekhq.dengjen;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatCode;
import static org.assertj.core.api.Assertions.assertThatThrownBy;
import static org.assertj.core.api.Assertions.within;
import static org.awaitility.Awaitility.await;

import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.List;
import java.util.Optional;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.Timeout;
import org.junit.jupiter.api.io.TempDir;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.CsvSource;

@Timeout(120)
class VoiceIntegrationTest {
  private static SynthesisParams params(SynthesisMode mode, boolean nonblocking) {
    return new SynthesisParams(mode, 50, 50, 50, 0, nonblocking);
  }

  private static void assertSuccessfulStream(Capture capture) {
    List<EventType> types = capture.types();
    assertThat(types).first().isEqualTo(EventType.SPEECH);
    assertThat(types).last().isEqualTo(EventType.FINISHED);
    assertThat(types.subList(0, types.size() - 1)).containsOnly(EventType.SPEECH);
    assertThat(capture.events).allSatisfy(e -> assertThat(e.error()).isNull());
    assertThat(capture.speechBytes()).isPositive().isEven();
    assertThat(capture.events.getLast().data()).isEmpty();
  }

  @Test
  void loadReportsFailedToLoadResourceForAMissingConfig() {
    assertThatThrownBy(() -> Voice.load("/nonexistent-dengjen-java-binding-test.json"))
        .isInstanceOfSatisfying(
            DengjenException.class,
            e -> {
              assertThat(e.errorCode()).isEqualTo(ErrorCode.FAILED_TO_LOAD_RESOURCE);
              assertThat(e).hasMessageContaining("/nonexistent-dengjen-java-binding-test.json");
            });
  }

  @Test
  void audioInfoOfBothVoicesIs22050HzMono16Bit() {
    for (Voice voice : new Voice[] {TestFixtures.loadStd(), TestFixtures.loadRt()}) {
      try (voice) {
        assertThat(voice.getAudioInfo()).isEqualTo(new AudioInfo(22050, 1, 2));
      }
    }
  }

  @Test
  void defaultSynthConfigMatchesTheVoiceConfigFile() {
    try (Voice voice = TestFixtures.loadStd()) {
      PiperSynthConfig cfg = voice.getDefaultSynthConfig();
      assertThat(cfg.speaker()).isEqualTo(-1);
      assertThat(cfg.lengthScale()).isEqualTo(1.0f);
      assertThat(cfg.noiseScale()).isCloseTo(0.667f, within(0.0001f));
      assertThat(cfg.noiseW()).isCloseTo(0.8f, within(0.0001f));
    }
  }

  @Test
  void synthesisParametersRoundTrip() {
    try (Voice voice = TestFixtures.loadStd()) {
      assertThat(voice.getSynthesisParameter("noise_scale"))
          .hasValueSatisfying(v -> assertThat(v).isCloseTo(0.667f, within(0.0001f)));
      voice.setSynthesisParameter("noise_scale", 0.5f);
      voice.setSynthesisParameter("length_scale", 1.25f);
      voice.setSynthesisParameter("noise_w", 0.25f);
      assertThat(voice.getSynthesisParameter("noise_scale")).contains(0.5f);
      assertThat(voice.getSynthesisParameter("length_scale")).contains(1.25f);
      assertThat(voice.getSynthesisParameter("noise_w")).contains(0.25f);
    }
  }

  @Test
  void unknownSynthesisParameterIsAbsentAndSettingItIsIgnored() {
    try (Voice voice = TestFixtures.loadStd()) {
      assertThat(voice.getSynthesisParameter("no_such_key")).isEqualTo(Optional.empty());
      assertThatCode(() -> voice.setSynthesisParameter("no_such_key", 1f))
          .doesNotThrowAnyException();
      assertThat(voice.getSynthesisParameter("no_such_key")).isEmpty();
    }
  }

  @Test
  void setSynthConfigIsVisibleThroughTheNamedParameters() {
    try (Voice voice = TestFixtures.loadStd()) {
      voice.setSynthConfig(new PiperSynthConfig(-1, 1.5f, 0.3f, 0.4f));
      assertThat(voice.getSynthesisParameter("length_scale")).contains(1.5f);
      assertThat(voice.getSynthesisParameter("noise_scale")).contains(0.3f);
      assertThat(voice.getSynthesisParameter("noise_w")).contains(0.4f);
    }
  }

  @ParameterizedTest(name = "blocking {0} on std voice")
  @CsvSource({"LAZY", "PARALLEL", "BATCHED"})
  void blockingSpeakDeliversSpeechThenFinishedBeforeReturning(SynthesisMode mode) {
    try (Voice voice = TestFixtures.loadStd();
        Capture capture = new Capture()) {
      voice.speak("Hello world.", params(mode, false), capture);
      assertThat(capture.terminal.getCount()).isZero();
      assertSuccessfulStream(capture);
      assertThat(capture.releases.get()).isEqualTo(1);
    }
  }

  @ParameterizedTest(name = "nonblocking {0} on std voice")
  @CsvSource({"LAZY", "PARALLEL", "BATCHED"})
  void nonblockingSpeakDeliversSpeechThenFinished(SynthesisMode mode) throws InterruptedException {
    try (Voice voice = TestFixtures.loadStd();
        Capture capture = new Capture()) {
      voice.speak("Hello world.", params(mode, true), capture);
      assertThat(capture.awaitTerminal(60)).isTrue();
      assertSuccessfulStream(capture);
      await().atMost(Duration.ofSeconds(10)).until(() -> capture.releases.get() == 1);
    }
  }

  @ParameterizedTest(name = "REALTIME nonblocking={0} on rt voice")
  @CsvSource({"false", "true"})
  void realtimeVoiceStreamsSeveralSpeechEventsThenFinished(boolean nonblocking)
      throws InterruptedException {
    try (Voice voice = TestFixtures.loadRt();
        Capture capture = new Capture()) {
      voice.speak("Hello world.", params(SynthesisMode.REALTIME, nonblocking), capture);
      assertThat(capture.awaitTerminal(60)).isTrue();
      assertSuccessfulStream(capture);
      assertThat(capture.events.size()).isGreaterThan(2);
    }
  }

  @Test
  void realtimeModeOnAVoiceWithoutStreamingDeliversASingleErrorEvent() throws InterruptedException {
    try (Voice voice = TestFixtures.loadStd();
        Capture capture = new Capture()) {
      voice.speak("Hello world.", params(SynthesisMode.REALTIME, false), capture);
      assertThat(capture.awaitTerminal(30)).isTrue();
      assertThat(capture.types()).containsExactly(EventType.ERROR);
      DengjenException error = capture.events.getFirst().error();
      assertThat(error).hasMessage("Streaming synthesis is not supported for this model");
      assertThat(error.errorCode()).isEqualTo(ErrorCode.UNSUPPORTED_OPERATION);
      assertThat(capture.releases.get()).isEqualTo(1);
    }
  }

  @Test
  void emptyTextProducesOnlyFinished() {
    try (Voice voice = TestFixtures.loadStd();
        Capture capture = new Capture()) {
      voice.speak("", params(SynthesisMode.LAZY, false), capture);
      assertThat(capture.types()).containsExactly(EventType.FINISHED);
      assertThat(capture.events.getFirst().data()).isEmpty();
    }
  }

  @Test
  void handlerReturningFalseStopsAfterTheFirstEventAndReleasesOnce() {
    try (Voice voice = TestFixtures.loadStd();
        Capture capture = new Capture()) {
      int[] calls = {0};
      voice.speak(
          "Hello world.",
          params(SynthesisMode.LAZY, false),
          e -> {
            calls[0]++;
            return false;
          });
      assertThat(calls[0]).isEqualTo(1);
      assertThat(capture.releases.get()).isEqualTo(1);
    }
  }

  @Test
  void speakWithNullTextThrowsAndReleasesTheRegistration() {
    try (Voice voice = TestFixtures.loadStd();
        Capture capture = new Capture()) {
      SynthesisParams lazy = params(SynthesisMode.LAZY, false);
      assertThatThrownBy(() -> voice.speak(null, lazy, capture))
          .isInstanceOf(NullPointerException.class);
      assertThat(capture.releases.get()).isEqualTo(1);
      assertThat(capture.events).isEmpty();
    }
  }

  @Test
  void speakToFileWritesAMonoPcmWavAt22050Hz(@TempDir Path dir) throws IOException {
    try (Voice voice = TestFixtures.loadStd()) {
      Path out = dir.resolve("out.wav");
      assertThat(
              voice.speakToFile("Hello world.", params(SynthesisMode.LAZY, false), out.toString()))
          .isTrue();
      byte[] wav = Files.readAllBytes(out);
      ByteBuffer b = ByteBuffer.wrap(wav).order(ByteOrder.LITTLE_ENDIAN);
      assertThat(new String(wav, 0, 4, StandardCharsets.US_ASCII)).isEqualTo("RIFF");
      assertThat(new String(wav, 8, 4, StandardCharsets.US_ASCII)).isEqualTo("WAVE");
      assertThat(b.getShort(20)).isEqualTo((short) 1);
      assertThat(b.getShort(22)).isEqualTo((short) 1);
      assertThat(b.getInt(24)).isEqualTo(22050);
      assertThat(b.getShort(34)).isEqualTo((short) 16);
      assertThat(b.getInt(40)).isEqualTo(wav.length - 44).isPositive();
    }
  }

  @Test
  void cancelOnAnIdleVoiceLeavesItUsable() {
    try (Voice voice = TestFixtures.loadStd();
        Capture capture = new Capture()) {
      voice.cancel();
      voice.speak("Hello world.", params(SynthesisMode.LAZY, false), capture);
      assertSuccessfulStream(capture);
    }
  }

  @Test
  @Timeout(30)
  void cancelAfterANonblockingRealtimeSpeakReturns() throws Exception {
    try (Voice voice = TestFixtures.loadRt();
        Capture capture = new Capture()) {
      voice.speak(
          "Hello world. This is a longer sentence to keep the stream busy.",
          params(SynthesisMode.REALTIME, true),
          capture);
      Thread canceller = new Thread(voice::cancel);
      canceller.start();
      canceller.join(5000);
      assertThat(canceller.isAlive()).isFalse();
    }
  }

  @Test
  void everyOperationOnAClosedVoiceThrowsInvalidHandleVoiceIsClosed(@TempDir Path dir) {
    Voice voice = TestFixtures.loadStd();
    voice.close();
    SynthesisParams p = params(SynthesisMode.LAZY, false);
    String wav = dir.resolve("x.wav").toString();
    List<org.assertj.core.api.ThrowableAssert.ThrowingCallable> calls =
        List.of(
            voice::getAudioInfo,
            voice::getDefaultSynthConfig,
            () -> voice.setSynthConfig(new PiperSynthConfig(0, 1f, 1f, 1f)),
            () -> voice.setSynthesisParameter("noise_scale", 1f),
            () -> voice.getSynthesisParameter("noise_scale"),
            () -> voice.speakToFile("x", p, wav),
            () -> voice.speak("x", p, e -> true),
            voice::cancel);
    try (Capture capture = new Capture()) {
      for (var call : calls) {
        assertThatThrownBy(call)
            .isInstanceOfSatisfying(
                DengjenException.class,
                e -> assertThat(e.errorCode()).isEqualTo(ErrorCode.INVALID_HANDLE))
            .hasMessage("voice is closed");
      }
      assertThat(capture.releases.get()).isZero();
    }
  }

  @Test
  void closeIsIdempotent() {
    Voice voice = TestFixtures.loadStd();
    voice.close();
    assertThatCode(voice::close).doesNotThrowAnyException();
    assertThatCode(voice::close).doesNotThrowAnyException();
  }
}
