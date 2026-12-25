package io.github.zirekhq.dengjen;

import java.util.Arrays;
import java.util.Objects;

/**
 * One event of a speak request: PCM bytes for SPEECH, the cause for ERROR. The record copies {@code
 * data} in and out, so a handler cannot change another handler's view of it.
 */
public record SynthesisEvent(EventType type, byte[] data, DengjenException error) {

  public SynthesisEvent {
    data = data == null ? null : data.clone();
  }

  @Override
  public byte[] data() {
    return data == null ? null : data.clone();
  }

  @Override
  public boolean equals(Object obj) {
    return this == obj
        || obj instanceof SynthesisEvent other
            && type == other.type
            && Arrays.equals(data, other.data)
            && Objects.equals(error, other.error);
  }

  @Override
  public int hashCode() {
    return Objects.hash(type, Arrays.hashCode(data), error);
  }

  @Override
  public String toString() {
    return "SynthesisEvent[type="
        + type
        + ", data="
        + Arrays.toString(data)
        + ", error="
        + error
        + "]";
  }
}
