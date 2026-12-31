package io.github.puflik.plinth.backup

import com.google.common.truth.Truth.assertThat
import io.github.puflik.plinth.SourceTree
import org.junit.Test

class PlnmCaptureBoundaryTest {
    @Test
    fun `capture components exist independently of core and writer`() {
        for (name in FILES) {
            val file = SourceTree.mainFile("backup/$name.kt")
            assertThat(file.isFile).isTrue()
            val source = file.readText()
            for (forbidden in FORBIDDEN) {
                assertThat(source.contains(forbidden)).isFalse()
            }
        }
    }

    @Test
    fun `capture contract and algorithm remain platform independent`() {
        for (name in FILES.take(2)) {
            val source = SourceTree.mainFile("backup/$name.kt").readText()
            assertThat(Regex("(?m)^import (android|androidx)\\.").containsMatchIn(source)).isFalse()
        }
    }

    private companion object {
        val FILES = listOf("PlnmCapture", "StrictPlnmCapture", "SafPlnmCapture")
        val FORBIDDEN =
            listOf(
                "io.github.puflik.plinth.ffi",
                "com.sun.jna",
                "PlinthCore",
                "MirrorFolder",
                "MirrorFile",
                "JournalMirror",
                "AppSettings",
                "DataStore",
                "SharedPreferences",
                "takePersistableUriPermission",
                "releasePersistableUriPermission",
                "grantUriPermission",
                "revokeUriPermission",
                "openOutputStream",
                "openTypedAssetFile",
                "createDocument",
                "deleteDocument",
                "renameDocument",
                "moveDocument",
                "copyDocument",
                "readBytes(",
                "mapNotNull",
                "GlobalScope",
                "ContentValues",
            )
    }
}
