package io.github.zirekhq.dengjen;

import java.util.Arrays;

/** The kind of a synthesis event; FINISHED and ERROR end a request. */
public enum EventType {
  SPEECH(0),
  FINISHED(1),
  ERROR(2);

  private final int value;

  EventType(int value) {
    this.value = value;
  }

  boolean isTerminal() {
    return this != SPEECH;
  }

  static EventType fromValue(int value) {
    return Arrays.stream(values())
        .filter(type -> type.value == value)
        .findFirst()
        .orElseThrow(
            () -> new IllegalArgumentException("unknown SynthesisEvent event_type: " + value));
  }
}
