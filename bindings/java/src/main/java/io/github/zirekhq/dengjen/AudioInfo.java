package io.github.zirekhq.dengjen;

/** The PCM format a voice produces. */
public record AudioInfo(int sampleRate, int numChannels, int sampleWidth) {}
