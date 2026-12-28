plugins {
    `java-library`
    kotlin("jvm") version "2.0.21"
}
repositories { mavenCentral() }
kotlin { jvmToolchain(17) }
sourceSets {
    main {
        java.srcDir("../generated/java")
        kotlin.srcDir("../generated/kotlin")
    }
}
dependencies {
    api("com.google.protobuf:protobuf-java:4.33.2")
    api("com.google.protobuf:protobuf-kotlin:4.33.2")
    implementation("com.google.protobuf:protobuf-java-util:4.33.2")
    testImplementation("junit:junit:4.13.2")
    implementation("com.google.code.gson:gson:2.13.2")
}
dependencyLocking { lockAllConfigurations() }
tasks.test {
    environment("CHEERS_CONTRACT_FIXTURES", file("../fixtures/protojson.json").absolutePath)
}
