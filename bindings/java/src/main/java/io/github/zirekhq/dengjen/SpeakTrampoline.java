package io.github.zirekhq.dengjen;

import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.ValueLayout;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.util.ArrayDeque;
import java.util.Deque;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicLong;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.Consumer;

/**
 * Routes native synthesis events to the handler of one {@code speak} request. Native code holds a
 * registry id, never a Java reference; the registration ends on a terminal event, a stop, a handler
 * failure, or the close of the owning voice.
 */
final class SpeakTrampoline {
  private static final byte CONTINUE = 0;
  private static final byte STOP = 1;

  /** Test seam: runs on every release of a live registration. */
  static final AtomicReference<Runnable> testCallReleased = new AtomicReference<>();

  private static final ThreadLocal<Deque<SpeakTrampoline>> RUNNING =
      ThreadLocal.withInitial(ArrayDeque::new);
  private static final Map<Long, SpeakTrampoline> REGISTRY = new ConcurrentHashMap<>();
  private static final AtomicLong NEXT_ID = new AtomicLong(1);
  private static final MemorySegment STUB = upcallStub();

  private final SynthesisEventHandler handler;
  private final Optional<Voice> owner;
  private final long id;
  private final AtomicReference<Throwable> handlerFailure = new AtomicReference<>();

  private SpeakTrampoline(SynthesisEventHandler handler, Optional<Voice> owner, long id) {
    this.handler = handler;
    this.owner = owner;
    this.id = id;
  }

  static SpeakTrampoline create(SynthesisEventHandler handler) {
    return register(new SpeakTrampoline(handler, Optional.empty(), NEXT_ID.getAndIncrement()));
  }

  /** Registers a request of {@code owner}, which releases it when the voice closes. */
  static SpeakTrampoline create(SynthesisEventHandler handler, Voice owner) {
    SpeakTrampoline trampoline =
        new SpeakTrampoline(handler, Optional.of(owner), NEXT_ID.getAndIncrement());
    owner.track(trampoline);
    return register(trampoline);
  }

  static MemorySegment stubPointer() {
    return STUB;
  }

  MemorySegment userData() {
    return MemorySegment.ofAddress(id);
  }

  void release() {
    owner.ifPresent(voice -> voice.untrack(this));
    if (REGISTRY.remove(id) != null) {
      Optional.ofNullable(testCallReleased.get()).ifPresent(Runnable::run);
    }
  }

  /**
   * Releases the request that an unload silences: this thread's innermost running one among {@code
   * requests}. libdengjen sends no terminal event to it. Every other request stays registered until
   * its own terminal event, which can follow an unload made from a callback.
   */
  static void releaseSilenced(Set<SpeakTrampoline> requests) {
    Deque<SpeakTrampoline> running = RUNNING.get();
    Optional<SpeakTrampoline> silenced = running.stream().filter(requests::contains).findFirst();
    forgetIdleThread(running);
    silenced.ifPresent(SpeakTrampoline::release);
  }

  /** The first throwable the handler threw, if any. */
  Optional<Throwable> handlerFailure() {
    return Optional.ofNullable(handlerFailure.get());
  }

  /**
   * The upcall. Frees the event before the handler runs and answers {@link #STOP} for an unknown
   * registration, an undecodable event, or a handler that fails or wants no more.
   */
  static byte invoke(MemorySegment event, MemorySegment userData) {
    return invoke(event, userData, SpeakTrampoline::freeEvent);
  }

  /** {@link #invoke(MemorySegment, MemorySegment)} with {@code free} releasing the event once. */
  static byte invoke(MemorySegment event, MemorySegment userData, Consumer<MemorySegment> free) {
    Optional<SpeakTrampoline> trampoline = Optional.empty();
    boolean freeAttempted = false;
    try {
      trampoline = Optional.ofNullable(REGISTRY.get(userData.address()));
      SynthesisEvent decoded = decode(event);
      freeAttempted = true;
      free.accept(event);
      return trampoline.map(t -> t.deliver(decoded)).orElse(STOP);
    } catch (Throwable t) {
      if (!freeAttempted) {
        freeQuietly(event, free);
      }
      trampoline.ifPresent(SpeakTrampoline::release);
      return STOP;
    }
  }

  private byte deliver(SynthesisEvent event) {
    boolean wantsMore;
    try {
      wantsMore = runHandler(event);
    } catch (Throwable t) {
      handlerFailure.compareAndSet(null, t);
      release();
      return STOP;
    }
    if (event.type().isTerminal() || !wantsMore) {
      release();
    }
    return wantsMore ? CONTINUE : STOP;
  }

  private boolean runHandler(SynthesisEvent event) {
    Deque<SpeakTrampoline> running = RUNNING.get();
    running.push(this);
    try {
      return handler.onEvent(event);
    } finally {
      running.pop();
      forgetIdleThread(running);
    }
  }

  private static void forgetIdleThread(Deque<SpeakTrampoline> running) {
    if (running.isEmpty()) {
      RUNNING.remove();
    }
  }

  private static void freeEvent(MemorySegment event) {
    Native.run(
        "libdengjenFreeSynthesisEvent",
        () -> {
          DengjenLib.get().freeSynthesisEvent.invokeExact(event);
        });
  }

  private static SynthesisEvent decode(MemorySegment event) {
    EventType type =
        EventType.fromValue(
            event.get(ValueLayout.JAVA_INT, DengjenLayouts.SYNTHESIS_EVENT_TYPE_OFFSET));
    return new SynthesisEvent(type, speechData(type, event), error(type, event));
  }

  private static byte[] speechData(EventType type, MemorySegment event) {
    long len = event.get(ValueLayout.JAVA_LONG, DengjenLayouts.SYNTHESIS_EVENT_LEN_OFFSET);
    return type == EventType.SPEECH && len > 0
        ? event
            .get(ValueLayout.ADDRESS, DengjenLayouts.SYNTHESIS_EVENT_DATA_OFFSET)
            .reinterpret(len)
            .toArray(ValueLayout.JAVA_BYTE)
        : new byte[0];
  }

  private static DengjenException error(EventType type, MemorySegment event) {
    MemorySegment error =
        event.get(ValueLayout.ADDRESS, DengjenLayouts.SYNTHESIS_EVENT_ERROR_PTR_OFFSET);
    return type == EventType.ERROR && !Native.isNull(error)
        ? DengjenException.borrowed(error)
        : null;
  }

  /** Used only while invoke already unwinds from another failure, which it reports as STOP. */
  private static void freeQuietly(MemorySegment event, Consumer<MemorySegment> free) {
    try {
      free.accept(event);
    } catch (Throwable ignored) {
      // A failure to free must not replace the failure already being reported.
    }
  }

  private static SpeakTrampoline register(SpeakTrampoline trampoline) {
    REGISTRY.put(trampoline.id, trampoline);
    return trampoline;
  }

  private static MemorySegment upcallStub() {
    try {
      return Linker.nativeLinker()
          .upcallStub(
              MethodHandles.lookup()
                  .findStatic(
                      SpeakTrampoline.class,
                      "invoke",
                      MethodType.methodType(byte.class, MemorySegment.class, MemorySegment.class)),
              FunctionDescriptor.of(
                  ValueLayout.JAVA_BYTE, DengjenLayouts.SYNTHESIS_EVENT, ValueLayout.ADDRESS),
              Arena.global());
    } catch (ReflectiveOperationException e) {
      throw new ExceptionInInitializerError(e);
    }
  }
}
