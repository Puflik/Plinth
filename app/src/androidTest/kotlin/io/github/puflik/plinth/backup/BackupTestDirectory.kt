package io.github.puflik.plinth.backup

import android.system.Os
import android.system.OsConstants
import java.io.File

private const val SYSTEM_USER_ALIAS = "/data/user/0"
private const val SYSTEM_DATA_ROOT = "/data/data"
private val PACKAGE_COMPONENT = Regex("[A-Za-z0-9_]+(?:\\.[A-Za-z0-9_]+)*")

/** Keeps the test cache directory, accepting only Android's exact user-0 system alias. */
internal fun backupTestDirectory(
    cacheDir: File,
    packageName: String,
): File {
    require(PACKAGE_COMPONENT.matches(packageName)) { "Invalid backup test package component: $packageName" }
    val usesSystemAlias =
        checkDirectoryComponents(
            cacheDir,
            allowSystemAlias = cacheDir.path == "$SYSTEM_USER_ALIAS/$packageName/cache",
        )
    val directory = if (usesSystemAlias) File("$SYSTEM_DATA_ROOT/$packageName/cache") else cacheDir
    if (usesSystemAlias) {
        checkDirectoryComponents(directory)
        val original = Os.lstat(cacheDir.path)
        val replacement = Os.lstat(directory.path)
        check(original.st_dev == replacement.st_dev && original.st_ino == replacement.st_ino) {
            "Backup test cache directory identity changed: $cacheDir -> $directory"
        }
    }
    return directory
}

private fun checkDirectoryComponents(
    directory: File,
    allowSystemAlias: Boolean = false,
): Boolean {
    require(directory.isAbsolute) { "Backup test cache directory must be absolute: $directory" }
    require(directory.path.split('/').none { it == "." || it == ".." }) {
        "Backup test cache directory contains a dot component: $directory"
    }
    var usesSystemAlias = false
    for (component in generateSequence(directory) { it.parentFile }.toList().asReversed()) {
        val mode = Os.lstat(component.path).st_mode
        if (OsConstants.S_ISDIR(mode)) continue
        check(
            allowSystemAlias &&
                component.path == SYSTEM_USER_ALIAS &&
                OsConstants.S_ISLNK(mode) &&
                Os.readlink(component.path) == SYSTEM_DATA_ROOT,
        ) { "Backup test path component is not an ordinary directory: $component" }
        usesSystemAlias = true
    }
    return usesSystemAlias
}
