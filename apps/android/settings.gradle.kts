pluginManagement {
    repositories {
        google {
            content {
                includeGroupByRegex("com\\.android.*")
                includeGroupByRegex("com\\.google.*")
                includeGroupByRegex("androidx.*")
            }
        }
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "Cheers"
include(":app")

// Consume the existing pinned JVM contract build without copying generated types.
includeBuild("../../packages/cheers-contracts/kotlin") {
    dependencySubstitution {
        substitute(module("com.cheers:contracts")).using(project(":"))
    }
}
