package io.github.puflik.plinth.ffi

import com.google.common.truth.Truth.assertThat
import io.github.puflik.plinth.SourceTree
import org.junit.Test
import java.lang.reflect.Modifier

class PlnmPreviewBridgeBoundaryTest {
    @Test
    fun `preview sources exist independently of activation writers settings and UI`() {
        for (name in FILES) {
            val file = SourceTree.mainFile("ffi/$name.kt")
            assertThat(file.isFile).isTrue()
            val source = file.readText()
            for (forbidden in FORBIDDEN) {
                assertThat(source.contains(forbidden)).isFalse()
            }
            assertThat(Regex("(?m)^import (android|androidx|dagger|javax\\.inject)\\.").containsMatchIn(source))
                .isFalse()
        }
    }

    @Test
    fun `public preview API exposes no generated or JNA types`() {
        val types =
            listOf(
                PlnmPreviewBridge::class.java,
                PlnmProposal::class.java,
                PlnmInspectResult.Ready::class.java,
                PlnmInspectResult.Failure::class.java,
                PlnmProposalRecheck.Failure::class.java,
                PlnmPreviewFailure.Capture::class.java,
                PlnmPreviewFailure.Native::class.java,
                PlnmPreviewSummary::class.java,
                PlnmPreviewFileSummary::class.java,
                PlnmPreviewRelation::class.java,
            )
        for (type in types) {
            val methods = type.declaredMethods.filter { Modifier.isPublic(it.modifiers) && !it.isSynthetic }
            for (method in methods) {
                val signature = method.genericReturnType.typeName + method.genericParameterTypes.joinToString()
                assertThat(signature.contains(".ffi.generated.")).isFalse()
                assertThat(signature.contains("com.sun.jna")).isFalse()
            }
        }
        assertThat(AutoCloseable::class.java.isAssignableFrom(PlnmProposal::class.java)).isFalse()
    }

    private companion object {
        val FILES = listOf("PlnmPreviewBridge", "PlnmPreviewModels")
        val FORBIDDEN =
            listOf(
                "PlinthCore",
                "Core.open",
                "CoreMirror",
                "CoreJournal",
                "JournalMirror",
                "MirrorFolder",
                "adopt",
                "AppSettings",
                "DataStore",
                "SharedPreferences",
                "GlobalScope",
                "takePersistableUriPermission",
                "releasePersistableUriPermission",
                "grantUriPermission",
                "revokeUriPermission",
                "openOutputStream",
                "openFileDescriptor",
                "createDocument",
                "deleteDocument",
                "renameDocument",
                "moveDocument",
                "copyDocument",
                "ContentResolver",
                "ContentValues",
                "FileOutputStream",
                "java.nio.file",
                "java.io.File",
                "com.sun.jna",
                "io.github.puflik.plinth.ui",
                "io.github.puflik.plinth.di",
            )
    }
}
