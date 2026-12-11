pluginManagement {
    repositories {
        // Google's mirror of Maven Central: Central answers 429 to shared CI and Renovate IPs.
        maven("https://maven-central.storage-download.googleapis.com/maven2/")
        gradlePluginPortal()
    }
}

plugins {
    id("org.gradle.toolchains.foojay-resolver-convention") version "1.0.0"
}

rootProject.name = "dengjen-tts"
