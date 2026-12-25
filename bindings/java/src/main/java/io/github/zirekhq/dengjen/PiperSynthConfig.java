package io.github.zirekhq.dengjen;

/** The synthesis settings of a Piper voice. */
public record PiperSynthConfig(int speaker, float lengthScale, float noiseScale, float noiseW) {}
