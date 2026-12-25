package io.github.zirekhq.dengjen;

import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;

/** Records the events of one speak call and counts registry releases while it runs. */
final class Capture implements SynthesisEventHandler, AutoCloseable {
  final List<SynthesisEvent> events = new CopyOnWriteArrayList<>();
  final CountDownLatch terminal = new CountDownLatch(1);
  final AtomicInteger releases = new AtomicInteger();
  private final Runnable previousHook;

  Capture() {
    previousHook = SpeakTrampoline.testCallReleased.get();
    SpeakTrampoline.testCallReleased.set(releases::incrementAndGet);
  }

  @Override
  public boolean onEvent(SynthesisEvent event) {
    events.add(event);
    if (event.type() != EventType.SPEECH) {
      terminal.countDown();
    }
    return true;
  }

  boolean awaitTerminal(long seconds) throws InterruptedException {
    return terminal.await(seconds, TimeUnit.SECONDS);
  }

  List<EventType> types() {
    return events.stream().map(SynthesisEvent::type).toList();
  }

  int speechBytes() {
    return events.stream()
        .filter(e -> e.type() == EventType.SPEECH)
        .mapToInt(e -> e.data().length)
        .sum();
  }

  @Override
  public void close() {
    SpeakTrampoline.testCallReleased.set(previousHook);
  }
}
