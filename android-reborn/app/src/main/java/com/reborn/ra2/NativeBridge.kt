package com.reborn.ra2

import android.graphics.Bitmap
import org.json.JSONArray
import org.json.JSONObject
import java.nio.ByteBuffer
import java.nio.ByteOrder

data class MapRenderResult(
    val bitmap: Bitmap?,
    val metadataJson: String,
    val error: String?
)

data class SpriteDecodeResult(
    val bitmap: Bitmap,
    val frameCount: Int
)

data class VoxelPreset(
    val id: String,
    val label: String,
    val vxlName: String,
    val hasTurret: Boolean,
    val hasBarrel: Boolean,
    val hasHva: Boolean,
    val sizeBytes: Int
)

data class AudioEntry(
    val source: String,
    val name: String,
    val label: String,
    val category: String,
    val sizeBytes: Int
)

object NativeBridge {
    init {
        System.loadLibrary("ra2_reborn")
    }

    external fun inspectAssets(assetDir: String): String
    external fun renderMapRgba(assetDir: String, mapName: String, maxWidth: Int): ByteArray?
    external fun decodeSpriteRgba(assetDir: String, shpName: String, palName: String, frameIndex: Int): ByteArray?

    external fun listVoxels(assetDir: String): String
    external fun renderVoxelRgba(
        assetDir: String,
        vxlName: String,
        palName: String,
        bodyFacing: Int,
        turretFacing: Int,
        houseName: String,
        zoom: Float,
        width: Int,
        height: Int
    ): ByteArray?

    external fun simStart(assetDir: String, mapWidth: Int, mapHeight: Int, seed: Long): String
    external fun simStartMap(assetDir: String, mapName: String, seed: Long): String
    external fun simStep(ticks: Int): String
    external fun simCommand(cmdJson: String): Boolean
    external fun simRenderRgba(width: Int, height: Int, selectedCsv: String): ByteArray?
    external fun simRenderMinimapRgba(width: Int, height: Int, selectedCsv: String): ByteArray?
    external fun simStop()

    external fun listAudio(assetDir: String): String
    external fun decodeAudioWav(assetDir: String, source: String, entryName: String): ByteArray?
    external fun decodeCameoRgba(assetDir: String, iconName: String): ByteArray?

    private fun decodeMetaImage(raw: ByteArray?, fallbackError: String): MapRenderResult {
        if (raw == null) return MapRenderResult(null, "", fallbackError)
        if (raw.size < 12) return MapRenderResult(null, "", "حجم الاستجابة غير صالح")

        val header = ByteBuffer.wrap(raw, 0, 12).order(ByteOrder.LITTLE_ENDIAN)
        val width = header.int
        val height = header.int
        val metaLen = header.int

        if (12 + metaLen > raw.size) {
            return MapRenderResult(null, "", "ترويسة البيانات تالفة")
        }
        val metaJson = String(raw, 12, metaLen, Charsets.UTF_8)
        if (width <= 0 || height <= 0) {
            val msg = runCatching { JSONObject(metaJson).optString("error") }
                .getOrNull()
                ?.takeIf { it.isNotBlank() }
                ?: fallbackError
            return MapRenderResult(null, metaJson, msg)
        }

        val pixelOffset = 12 + metaLen
        val expectedPixels = width * height * 4
        if (pixelOffset + expectedPixels > raw.size) {
            return MapRenderResult(null, metaJson, "بيانات البكسلات غير مكتملة")
        }

        val bmp = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        bmp.copyPixelsFromBuffer(ByteBuffer.wrap(raw, pixelOffset, expectedPixels))
        return MapRenderResult(bmp, metaJson, null)
    }

    fun renderMap(assetDir: String, mapName: String, maxWidth: Int = 2048): MapRenderResult =
        decodeMetaImage(renderMapRgba(assetDir, mapName, maxWidth), "تعذّر رسم الخريطة")

    fun renderVoxel(
        assetDir: String,
        vxlName: String,
        palName: String,
        bodyFacing: Int,
        turretFacing: Int,
        houseName: String,
        zoom: Float = 1.15f,
        width: Int = 420,
        height: Int = 340
    ): MapRenderResult = decodeMetaImage(
        renderVoxelRgba(assetDir, vxlName, palName, bodyFacing, turretFacing, houseName, zoom, width, height),
        "تعذّر رسم نموذج VXL"
    )

    fun loadVoxelPresets(assetDir: String): List<VoxelPreset> = runCatching {
        val arr = JSONArray(listVoxels(assetDir))
        buildList {
            for (i in 0 until arr.length()) {
                val o = arr.getJSONObject(i)
                add(
                    VoxelPreset(
                        id = o.optString("id"),
                        label = o.optString("label"),
                        vxlName = o.optString("vxl_name"),
                        hasTurret = o.optBoolean("has_turret"),
                        hasBarrel = o.optBoolean("has_barrel"),
                        hasHva = o.optBoolean("has_hva"),
                        sizeBytes = o.optInt("size_bytes")
                    )
                )
            }
        }
    }.getOrDefault(emptyList())

    fun decodeSprite(assetDir: String, shpName: String, palName: String, frameIndex: Int): SpriteDecodeResult? {
        val raw = decodeSpriteRgba(assetDir, shpName, palName, frameIndex) ?: return null
        if (raw.size < 12) return null

        val header = ByteBuffer.wrap(raw, 0, 12).order(ByteOrder.LITTLE_ENDIAN)
        val width = header.int
        val height = header.int
        val frameCount = header.int
        if (width <= 0 || height <= 0) return null

        val expectedPixels = width * height * 4
        if (12 + expectedPixels > raw.size) return null

        val bmp = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        bmp.copyPixelsFromBuffer(ByteBuffer.wrap(raw, 12, expectedPixels))
        return SpriteDecodeResult(bmp, frameCount)
    }

    private fun decodeRawImage(raw: ByteArray?): Bitmap? {
        if (raw == null || raw.size < 12) return null
        val header = ByteBuffer.wrap(raw, 0, 12).order(ByteOrder.LITTLE_ENDIAN)
        val w = header.int
        val h = header.int
        header.int // reserved
        if (w <= 0 || h <= 0) return null
        val expectedPixels = w * h * 4
        if (12 + expectedPixels > raw.size) return null
        val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        bmp.copyPixelsFromBuffer(ByteBuffer.wrap(raw, 12, expectedPixels))
        return bmp
    }

    fun renderSimFrame(width: Int, height: Int, selectedIds: Set<Int>): Bitmap? =
        decodeRawImage(simRenderRgba(width, height, selectedIds.joinToString(",")))

    fun renderSimMinimap(width: Int, height: Int, selectedIds: Set<Int>): Bitmap? =
        decodeRawImage(simRenderMinimapRgba(width, height, selectedIds.joinToString(",")))

    fun decodeCameoIcon(assetDir: String, iconName: String): Bitmap? =
        decodeRawImage(decodeCameoRgba(assetDir, iconName))

    fun loadAudioEntries(assetDir: String): List<AudioEntry> = runCatching {
        val arr = JSONArray(listAudio(assetDir))
        buildList {
            for (i in 0 until arr.length()) {
                val o = arr.getJSONObject(i)
                add(
                    AudioEntry(
                        source = o.optString("source"),
                        name = o.optString("name"),
                        label = o.optString("label"),
                        category = o.optString("category"),
                        sizeBytes = o.optInt("size_bytes")
                    )
                )
            }
        }
    }.getOrDefault(emptyList())
}
