package io.github.zirekhq.dengjen;

/** Receives the events of one speak request. */
@FunctionalInterface
public interface SynthesisEventHandler {
  /** Returns true to keep synthesizing, false to stop the request. */
  boolean onEvent(SynthesisEvent event);
}
