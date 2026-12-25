import java.security.MessageDigest
import java.util.Properties
import org.gradle.internal.os.OperatingSystem






// JReleaser needs GpgObjectSigner, which JGit 7 removed; git-versioning 7 needs
// PersonIdent.getWhenAsInstant, which JGit 6.10 added. Spotless would otherwise pull JGit 7.
buildscript {
    configurations.classpath {
        resolutionStrategy {
            force("org.eclipse.jgit:org.eclipse.jgit:6.10.1.202505221210-r")
        }
    }
}

plugins {
    java
    jacoco
    `jvm-test-suite`
    `maven-publish`
    alias(libs.plugins.git.version)
    alias(libs.plugins.jreleaser)
    alias(libs.plugins.spotless)
}

group = "io.github.zirekhq"
version = "0.0.0-SNAPSHOT"

val snapshotVersion =
    "\${describe.tag.version.major}.\${describe.tag.version.minor}.\${describe.tag.version.patch.next}-SNAPSHOT"

gitVersioning.apply {
    refs {
        branch("main") { version = snapshotVersion }
        tag("java-v(?<version>.*)") { version = "\${ref.version}" }
    }
    
    
    describeTagPattern = "java-v.*"
    rev { version = snapshotVersion }
}

fun currentNativeClassifier(): String {
    val os = OperatingSystem.current()
    val arch = System.getProperty("os.arch").lowercase()
    val isArm64 = arch == "aarch64" || arch == "arm64"
    val isX64 = arch == "x86_64" || arch == "amd64" || arch == "x64"
    return when {
        os.isWindows && isX64 -> "windows-x64"
        os.isMacOsX && isArm64 -> "macos-aarch64"
        os.isLinux && isArm64 -> "linux-aarch64"
        os.isLinux && isX64 -> "linux-x86_64"
        else -> throw GradleException("nativeTestJar: unsupported platform (os=$os, arch=$arch)")
    }
}





val devNativeLibraryFile: File =
    file("../../target/release/${System.mapLibraryName("libdengjen")}")

val nativeTestJar by tasks.registering(Jar::class) {
    archiveBaseName.set("dengjen-java-bindings-native-test")
    archiveClassifier.set(currentNativeClassifier())
    val nativeLibraryFile = devNativeLibraryFile
    from(nativeLibraryFile) { into("natives/${currentNativeClassifier()}") }
    doFirst {
        check(nativeLibraryFile.exists()) {
            "libdengjen not built at $nativeLibraryFile -- run `make native` first"
        }
    }
}

java {
    toolchain {
        languageVersion = JavaLanguageVersion.of(25)
    }
    withSourcesJar()
    withJavadocJar()
}

// The Foreign Function and Memory API is final from Java 22, the oldest runtime the binding supports.
tasks.withType<JavaCompile>().configureEach {
    options.release = 22
}

// The javadoc tool copies ~4 MB of DejaVu fonts into every output; browsers fall back to system fonts.
tasks.named<Jar>("javadocJar") {
    exclude("resource-files/fonts/**")
}

repositories {
    // Google's mirror of Maven Central: Central answers 429 to shared CI and Renovate IPs.
    maven("https://maven-central.storage-download.googleapis.com/maven2/")
    mavenCentral()
}

dependencyLocking {
    lockAllConfigurations()
}

testing {
    suites {
        val test by getting(JvmTestSuite::class) {
            dependencies {
                implementation(libs.assertj.core)
            }
            useJUnitJupiter(libs.versions.junit.jupiter.get())
        }
        val integrationTest by registering(JvmTestSuite::class) {
            dependencies {
                implementation(project())
                implementation(libs.assertj.core)
                implementation(libs.awaitility)
            }
            useJUnitJupiter(libs.versions.junit.jupiter.get())
            targets {
                all {
                    testTask.configure {
                        shouldRunAfter(test)
                    }
                }
            }
        }
        
        
        
        val e2e by registering(JvmTestSuite::class) {
            dependencies {
                implementation(project())
                implementation(libs.assertj.core)
            }
            useJUnitJupiter(libs.versions.junit.jupiter.get())
            targets {
                all {
                    testTask.configure {
                        shouldRunAfter(integrationTest)
                    }
                }
            }
        }
        val nativeLoaderTest by registering(JvmTestSuite::class) {
            dependencies {
                implementation(project())
                implementation(libs.assertj.core)
            }
            useJUnitJupiter(libs.versions.junit.jupiter.get())
            targets {
                all {
                    testTask.configure {
                        dependsOn(nativeTestJar)
                        
                        
                        
                        classpath += files(nativeTestJar.map { it.archiveFile })
                        jvmArgs("--enable-native-access=ALL-UNNAMED")
                        shouldRunAfter(tasks.test)
                    }
                }
            }
        }
    }
}

tasks.withType<Test>().configureEach {
    jvmArgs("--enable-native-access=ALL-UNNAMED")
}





val devNativeLibraryPath = devNativeLibraryFile.absolutePath

listOf("test", "integrationTest", "e2e").forEach { suiteName ->
    tasks.named<Test>(suiteName) {
        systemProperty("dengjen.native.library.path", devNativeLibraryPath)
    }
}





// Forwards the STT test inputs from the environment: the natives directory, and a model for the
// recognition cases, which skip when unset.
listOf("test", "integrationTest").forEach { suiteName ->
    tasks.named<Test>(suiteName) {
        mapOf(
            "DENGJEN_STT_NATIVE_DIR" to "dengjen.stt.native.dir",
            "DENGJEN_STT_MODEL_DIR" to "dengjen.stt.model.dir",
            "DENGJEN_STT_MODEL_SHA256" to "dengjen.stt.model.sha256",
        ).forEach { (variable, property) ->
            System.getenv(variable)?.let { systemProperty(property, it) }
        }
    }
}

// Runs the unit and integration suites again on Java 22, the oldest runtime the classes target.
val java22Suites =
    listOf("test", "integrationTest").map { suiteName ->
        val suite = tasks.named<Test>(suiteName)
        tasks.register<Test>("${suiteName}Java22") {
            description = "Runs the $suiteName suite on a Java 22 runtime."
            group = LifecycleBasePlugin.VERIFICATION_GROUP
            testClassesDirs = suite.get().testClassesDirs
            classpath = suite.get().classpath
            systemProperties(suite.get().systemProperties)
            javaLauncher = javaToolchains.launcherFor { languageVersion = JavaLanguageVersion.of(22) }
            useJUnitPlatform()
            shouldRunAfter(suite)
        }
    }

tasks.named("check") {
    dependsOn(java22Suites)
}

tasks.jacocoTestReport {
    dependsOn(tasks.test, testing.suites.named("integrationTest"), testing.suites.named("e2e"))
    executionData(fileTree(layout.buildDirectory.dir("jacoco")).include("*.exec"))
    reports {
        xml.required.set(true)
        html.required.set(false)
    }
}

spotless {
    java {
        googleJavaFormat()
    }
}

val stagingDir: Provider<Directory> = layout.buildDirectory.dir("staging-deploy")

publishing {
    publications {
        create<MavenPublication>("maven") {
            from(components["java"])
            pom {
                name.set("dengjen-tts")
                description.set("Java bindings for libdengjen, the C API for dengjen-tts.")
                url.set("https://github.com/ZirekHQ/dengjen")
                licenses {
                    license {
                        name.set("GPL-3.0-or-later")
                        url.set("https://www.gnu.org/licenses/gpl-3.0.txt")
                        distribution.set("repo")
                    }
                }
                scm {
                    connection.set("scm:git:https://github.com/ZirekHQ/dengjen.git")
                    developerConnection.set("scm:git:git@github.com:ZirekHQ/dengjen.git")
                    url.set("https://github.com/ZirekHQ/dengjen.git")
                }
                developers {
                    developer {
                        id.set("austek")
                        name.set("Ali Ustek")
                    }
                }
            }
        }
    }
    repositories {
        maven { url = uri(stagingDir.get()) }
    }
}

tasks.named("check") {
    dependsOn(testing.suites.named("integrationTest"))
    dependsOn(testing.suites.named("e2e"))
}

val nativeClassifiers = listOf("linux-x86_64", "linux-aarch64", "windows-x64", "macos-aarch64")



fun expectedNativeLibraryFileName(classifier: String): String =
    when (classifier) {
        "linux-x86_64", "linux-aarch64" -> "liblibdengjen.so"
        "windows-x64" -> "libdengjen.dll"
        "macos-aarch64" -> "liblibdengjen.dylib"
        else -> throw GradleException("unknown classifier: $classifier")
    }

val nativeArtifactsDir: Directory =
    layout.projectDirectory.dir((findProperty("nativeArtifactsDir") as String?) ?: "native-artifacts")

// The native libraries ship once per native change as their own artifact, one classifier jar per
// platform, so a binding-only release uploads a few KB. natives.fingerprint is regenerated with
// scripts/natives-fingerprint.sh --update; bump nativesVersion whenever it changes.
val nativesVersion = "1.0.80"
val nativesArtifactId = "dengjen-tts-natives"
val nativesFingerprint: String = file("natives.fingerprint").readText().trim()

val skipNativesPublish = providers.gradleProperty("skipNativesPublish").map(String::toBoolean).orElse(false)

val publishRequested =
    gradle.startParameter.taskNames.any { it.contains("publish", ignoreCase = true) || it.contains("jreleaser", ignoreCase = true) }

val nativeClassifierJars =
    nativeClassifiers.associateWith { classifier ->
        tasks.register<Jar>("nativeJar-$classifier") {
            archiveBaseName.set(nativesArtifactId)
            archiveVersion.set(nativesVersion)
            archiveClassifier.set(classifier)
            val sourceDir = nativeArtifactsDir.dir(classifier)
            from(sourceDir) { into("natives/$classifier") }
            onlyIf { !skipNativesPublish.get() && (sourceDir.asFile.exists() || publishRequested) }
            doFirst {
                val expectedName = expectedNativeLibraryFileName(classifier)
                val files = sourceDir.asFile.listFiles().orEmpty()
                check(files.size == 1 && files[0].isFile && files[0].name == expectedName) {
                    "expected exactly one file named '$expectedName' in $sourceDir, found ${files.toList()}"
                }
            }
        }
    }

// Maven Central requires sources and javadoc jars for every artifact; these carry a note only.
val nativesAuxiliaryJars =
    listOf("sources", "javadoc").map { kind ->
        tasks.register<Jar>("natives${kind.replaceFirstChar { it.uppercase() }}Jar") {
            archiveBaseName.set(nativesArtifactId)
            archiveVersion.set(nativesVersion)
            archiveClassifier.set(kind)
            from(resources.text.fromString("$nativesArtifactId ships binaries only; see https://github.com/ZirekHQ/dengjen.\n")) {
                rename { "README.txt" }
            }
        }
    }

publishing {
    publications {
        create<MavenPublication>("natives") {
            artifactId = nativesArtifactId
            version = nativesVersion
            nativeClassifierJars.values.forEach { jarTask -> artifact(jarTask) }
            nativesAuxiliaryJars.forEach { jarTask -> artifact(jarTask) }
            pom {
                name.set("dengjen-tts-natives")
                description.set("Native libdengjen libraries (one classifier per platform) for the dengjen-tts Java bindings.")
                url.set("https://github.com/ZirekHQ/dengjen")
                licenses {
                    license {
                        name.set("GPL-3.0-or-later")
                        url.set("https://www.gnu.org/licenses/gpl-3.0.txt")
                        distribution.set("repo")
                    }
                }
                scm {
                    connection.set("scm:git:https://github.com/ZirekHQ/dengjen.git")
                    developerConnection.set("scm:git:git@github.com:ZirekHQ/dengjen.git")
                    url.set("https://github.com/ZirekHQ/dengjen.git")
                }
                developers {
                    developer {
                        id.set("austek")
                        name.set("Ali Ustek")
                    }
                }
                // The release workflow compares this with natives.fingerprint to catch a missed version bump.
                properties.put("dengjen.natives.fingerprint", nativesFingerprint)
            }
        }
    }
}

// The speech recognition libraries ship as their own artifact, so text-to-speech users never
// download them. The assembled native directories (scripts/assemble-natives.sh) are staged under
// stt-native-artifacts/<classifier>; the jars leave out ONNX Runtime, which the binding downloads.
val sttNativesVersion = "1.0.36"
val sttNativesArtifactId = "dengjen-stt-natives"
val sttNativesFingerprint: String = file("stt-natives.fingerprint").readText().trim()
val sttNativeClassifiers = listOf("linux-x86_64", "windows-x64", "macos-aarch64")
val sttNativeArtifactsDir: Directory =
    layout.projectDirectory.dir((findProperty("sttNativeArtifactsDir") as String?) ?: "stt-native-artifacts")
val sttLibraryPatterns = listOf("*dengjen_stt*", "*sherpa-onnx-c-api*")

val skipSttNativesPublish = providers.gradleProperty("skipSttNativesPublish").map(String::toBoolean).orElse(false)

fun isSttLibrary(name: String): Boolean =
    name.contains("dengjen_stt") || name.contains("sherpa-onnx-c-api") || name.contains("onnxruntime")

fun sha256Of(file: File): String =
    MessageDigest.getInstance("SHA-256").digest(file.readBytes()).joinToString("") { "%02x".format(it) }

// The jar leaves the runtime out only when the pinned download is the very file the libraries were
// staged with; returns the name they link against.
fun pinnedSttRuntimeName(classifier: String, sourceDir: File, staged: List<String>): String {
    val pin = Properties().apply {
        file("src/main/resources/onnxruntime/dengjen.stt.onnxruntime/$classifier.properties").inputStream().use(::load)
    }
    val linked = pin.getProperty("file")
    val runtimes = staged.filter { it.contains("onnxruntime") }
    check(runtimes == listOf(linked) && sha256Of(sourceDir.resolve(linked)) == pin.getProperty("sha256")) {
        "the ONNX Runtime in $sourceDir ($runtimes) is not the file pinned in dengjen.stt.onnxruntime/$classifier.properties"
    }
    return linked
}

val sttNativeClassifierJars =
    sttNativeClassifiers.associateWith { classifier ->
        val sourceDir = sttNativeArtifactsDir.dir(classifier)
        val manifest = layout.buildDirectory.file("stt-manifest/$classifier/MANIFEST")
        val runtimeName = layout.buildDirectory.file("stt-manifest/$classifier/RUNTIME_NAME")
        val manifestTask =
            tasks.register("sttManifest-$classifier") {
                outputs.files(manifest, runtimeName)
                outputs.upToDateWhen { false }
                onlyIf { sourceDir.asFile.exists() }
                doLast {
                    val staged = sourceDir.asFile.listFiles().orEmpty().map { it.name }.filter(::isSttLibrary).sorted()
                    check(staged.any { it.contains("dengjen_stt") }) {
                        "no libdengjen_stt library in $sourceDir, found $staged"
                    }
                    val linked = pinnedSttRuntimeName(classifier, sourceDir.asFile, staged)
                    manifest.get().asFile.also { it.parentFile.mkdirs() }.writeText((staged - linked).joinToString("\n") + "\n")
                    runtimeName.get().asFile.writeText(linked + "\n")
                }
            }
        tasks.register<Jar>("sttNativeJar-$classifier") {
            archiveBaseName.set(sttNativesArtifactId)
            archiveVersion.set(sttNativesVersion)
            archiveClassifier.set(classifier)
            from(sourceDir) {
                into("natives/$classifier")
                include(sttLibraryPatterns)
            }
            from(manifestTask) { into("natives/$classifier") }
            onlyIf { !skipSttNativesPublish.get() && (sourceDir.asFile.exists() || publishRequested) }
            doFirst {
                check(manifest.get().asFile.exists()) { "no STT natives staged in $sourceDir" }
            }
        }
    }

val sttNativesAuxiliaryJars =
    listOf("sources", "javadoc").map { kind ->
        tasks.register<Jar>("sttNatives${kind.replaceFirstChar { it.uppercase() }}Jar") {
            archiveBaseName.set(sttNativesArtifactId)
            archiveVersion.set(sttNativesVersion)
            archiveClassifier.set(kind)
            from(resources.text.fromString("$sttNativesArtifactId ships binaries only; see https://github.com/ZirekHQ/dengjen.\n")) {
                rename { "README.txt" }
            }
        }
    }

publishing {
    publications {
        create<MavenPublication>("sttNatives") {
            artifactId = sttNativesArtifactId
            version = sttNativesVersion
            sttNativeClassifierJars.values.forEach { jarTask -> artifact(jarTask) }
            sttNativesAuxiliaryJars.forEach { jarTask -> artifact(jarTask) }
            pom {
                name.set("dengjen-stt-natives")
                description.set("Native libdengjen-stt and sherpa-onnx libraries (one classifier per platform) for the dengjen-tts Java bindings.")
                url.set("https://github.com/ZirekHQ/dengjen")
                licenses {
                    license {
                        name.set("GPL-3.0-or-later")
                        url.set("https://www.gnu.org/licenses/gpl-3.0.txt")
                        distribution.set("repo")
                    }
                }
                scm {
                    connection.set("scm:git:https://github.com/ZirekHQ/dengjen.git")
                    developerConnection.set("scm:git:git@github.com:ZirekHQ/dengjen.git")
                    url.set("https://github.com/ZirekHQ/dengjen.git")
                }
                developers {
                    developer {
                        id.set("austek")
                        name.set("Ali Ustek")
                    }
                }
                // The release workflow compares this with stt-natives.fingerprint to catch a missed version bump.
                properties.put("dengjen.stt.natives.fingerprint", sttNativesFingerprint)
            }
        }
    }
}

tasks.withType<PublishToMavenRepository>().configureEach {
    onlyIf { !(publication.name == "natives" && skipNativesPublish.get()) }
    onlyIf { !(publication.name == "sttNatives" && skipSttNativesPublish.get()) }
}

tasks.withType<PublishToMavenLocal>().configureEach {
    onlyIf { !(publication.name == "natives" && skipNativesPublish.get()) }
    onlyIf { !(publication.name == "sttNatives" && skipSttNativesPublish.get()) }
}

configure<org.jreleaser.gradle.plugin.JReleaserExtension> {
    // Validates and logs everything (signing, Maven Central deploy, GitHub
    // Release) without performing the remote writes -- the Gradle plugin
    // doesn't pick up JRELEASER_DRY_RUN from the environment on its own,
    // unlike the CLI/Maven, so it's wired through explicitly here.
    dryrun = providers.environmentVariable("JRELEASER_DRY_RUN_OVERRIDE").orNull == "true"
    gitRootSearch = true
    release {
        github {


            skipTag = true




            tagName = "java-v{{projectVersion}}"




            // Overrides JReleaser's auto-detected changelog baseline (the
            // previous java-v* release) -- for testing/dry runs against an
            // arbitrary prior version. Unset means auto-detect, same as
            // before this override existed.
            providers.environmentVariable("JRELEASER_PREVIOUS_TAG_OVERRIDE").orNull
                ?.let { previousTagName = it }
            immutableRelease = true
            changelog {
                formatted = org.jreleaser.model.Active.ALWAYS
                preset = "conventional-commits"
                links = true
            }
        }
    }
    signing {
        pgp {
            active = org.jreleaser.model.Active.ALWAYS
            armored = true
        }
    }
    deploy {
        maven {
            mavenCentral {
                register("sonatype") {
                    active = org.jreleaser.model.Active.ALWAYS
                    url = "https://central.sonatype.com/api/v1/publisher"
                    stagingRepository(stagingDir.get().toString())
                    // UPLOAD leaves the bundle as a USER_MANAGED deployment that release.yaml
                    // promotes or drops later (scripts/central-deployment.sh); unset is FULL.
                    providers.environmentVariable("JRELEASER_MAVENCENTRAL_STAGE_OVERRIDE").orNull
                        ?.let { setStage(it) }
                }
            }
        }
    }
}
