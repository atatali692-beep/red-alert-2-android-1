package com.reborn.ra2

import android.content.Context
import android.net.Uri
import androidx.documentfile.provider.DocumentFile
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.BufferedInputStream
import java.io.File
import java.io.FileOutputStream
import java.util.zip.ZipInputStream

data class ImportProgress(
    val currentFile: String,
    val filesCopied: Int,
    val bytesCopied: Long
)

object AssetImporter {
    private const val ASSETS_DIR_NAME = "ra2_assets"
    private val ALLOWED_EXTENSIONS = setOf("mix", "ini", "csf", "wav")

    fun getAssetsDir(context: Context): File = File(context.filesDir, ASSETS_DIR_NAME)

    fun hasImportedAssets(context: Context): Boolean {
        val dir = getAssetsDir(context)
        return dir.exists() && (dir.listFiles()?.isNotEmpty() == true)
    }

    fun clearImportedAssets(context: Context) {
        getAssetsDir(context).deleteRecursively()
    }

    /**
     * Imports asset files read-only from a user-selected ZIP archive into app-private storage.
     * Executables (.exe/.dll) are strictly ignored. Original ZIP is never modified.
     */
    suspend fun importFromZip(
        context: Context,
        zipUri: Uri,
        onProgress: (ImportProgress) -> Unit
    ): Result<File> = withContext(Dispatchers.IO) {
        runCatching {
            val targetDir = getAssetsDir(context)
            targetDir.deleteRecursively()
            targetDir.mkdirs()

            val canonicalRoot = targetDir.canonicalPath + File.separator
            var filesCopied = 0
            var bytesCopied = 0L
            val buffer = ByteArray(64 * 1024)

            val input = context.contentResolver.openInputStream(zipUri)
                ?: error("تعذّر فتح ملف ZIP المحدد")

            input.use { raw ->
                ZipInputStream(BufferedInputStream(raw)).use { zis ->
                    var entry = zis.nextEntry
                    while (entry != null) {
                        if (!entry.isDirectory) {
                            val normalized = entry.name.replace('\\', '/')
                            val baseName = normalized.substringAfterLast('/')
                            val ext = baseName.substringAfterLast('.', "").lowercase()

                            if (baseName.isNotEmpty() && ext in ALLOWED_EXTENSIONS) {
                                val lowerPath = normalized.lowercase()
                                val destFile = if (lowerPath.contains("/taunts/") || lowerPath.startsWith("taunts/")) {
                                    File(File(targetDir, "Taunts"), baseName)
                                } else {
                                    File(targetDir, baseName)
                                }

                                // Guard against ZIP Slip path traversal.
                                if (!destFile.canonicalPath.startsWith(canonicalRoot)) {
                                    error("مسار غير آمن داخل الأرشيف: ${entry.name}")
                                }

                                destFile.parentFile?.mkdirs()
                                onProgress(ImportProgress(baseName, filesCopied, bytesCopied))
                                FileOutputStream(destFile).use { out ->
                                    var read = zis.read(buffer)
                                    while (read != -1) {
                                        out.write(buffer, 0, read)
                                        bytesCopied += read
                                        read = zis.read(buffer)
                                    }
                                }
                                filesCopied++
                            }
                        }
                        zis.closeEntry()
                        entry = zis.nextEntry
                    }
                }
            }

            if (filesCopied == 0) {
                error("لم يُعثر على أي ملفات MIX أو WAV أو INI داخل الأرشيف")
            }
            targetDir
        }
    }

    /**
     * Imports asset files read-only from a user-selected directory via Android SAF.
     * Executables (.exe/.dll) are strictly ignored. Original folder is never modified.
     */
    suspend fun importFromFolder(
        context: Context,
        treeUri: Uri,
        onProgress: (ImportProgress) -> Unit
    ): Result<File> = withContext(Dispatchers.IO) {
        runCatching {
            val rootDoc = DocumentFile.fromTreeUri(context, treeUri)
                ?: error("تعذّر الوصول إلى المجلد المحدد")

            val targetDir = getAssetsDir(context)
            targetDir.deleteRecursively()
            targetDir.mkdirs()

            var filesCopied = 0
            var bytesCopied = 0L
            val buffer = ByteArray(64 * 1024)

            fun copyDocTree(dir: DocumentFile, inTaunts: Boolean) {
                for (child in dir.listFiles()) {
                    val name = child.name ?: continue
                    if (child.isDirectory) {
                        if (name.equals("taunts", ignoreCase = true)) {
                            copyDocTree(child, inTaunts = true)
                        }
                        continue
                    }

                    val ext = name.substringAfterLast('.', "").lowercase()
                    if (ext !in ALLOWED_EXTENSIONS) continue

                    val destFile = if (inTaunts) {
                        File(File(targetDir, "Taunts"), name)
                    } else {
                        File(targetDir, name)
                    }
                    destFile.parentFile?.mkdirs()

                    onProgress(ImportProgress(name, filesCopied, bytesCopied))
                    context.contentResolver.openInputStream(child.uri)?.use { inp ->
                        FileOutputStream(destFile).use { out ->
                            var read = inp.read(buffer)
                            while (read != -1) {
                                out.write(buffer, 0, read)
                                bytesCopied += read
                                read = inp.read(buffer)
                            }
                        }
                        filesCopied++
                    }
                }
            }

            copyDocTree(rootDoc, inTaunts = false)

            if (filesCopied == 0) {
                error("لم يُعثر على أي ملفات MIX أو WAV أو INI داخل المجلد")
            }
            targetDir
        }
    }
}
