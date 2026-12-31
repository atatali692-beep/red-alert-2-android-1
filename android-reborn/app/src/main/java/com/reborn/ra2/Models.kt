package com.reborn.ra2

import org.json.JSONArray
import org.json.JSONObject

data class MixStatus(
    val filename: String,
    val status: String,
    val sizeBytes: Long,
    val encrypted: Boolean,
    val hasChecksum: Boolean,
    val entryCount: Int,
    val error: String?
)

data class NestedMixStatus(
    val parent: String,
    val name: String,
    val sizeBytes: Long,
    val encrypted: Boolean?,
    val entryCount: Int?
)

data class RulesSummary(
    val sizeBytes: Int,
    val totalSections: Int,
    val rulesName: String?,
    val countries: List<String>,
    val sides: List<String>,
    val infantryCount: Int,
    val vehicleCount: Int,
    val aircraftCount: Int,
    val buildingCount: Int,
    val superweaponCount: Int,
    val warheadCount: Int,
    val animationCount: Int,
    val overlayCount: Int,
    val voxelAnimCount: Int
)

data class ArtSummary(
    val sizeBytes: Int,
    val totalSections: Int
)

data class CsfSummary(
    val sizeBytes: Int,
    val version: Int,
    val labelCount: Int,
    val stringCount: Int,
    val languageId: Int,
    val languageName: String
)

data class InspectionReport(
    val rootDir: String,
    val skirmishReady: Boolean,
    val campaignReady: Boolean,
    val mixFiles: List<MixStatus>,
    val nestedArchives: List<NestedMixStatus>,
    val rules: RulesSummary?,
    val art: ArtSummary?,
    val csf: CsfSummary?,
    val mapNames: List<String>,
    val themeTracks: List<String>,
    val tauntCount: Int,
    val warnings: List<String>,
    val rawError: String? = null
)

fun parseInspectionReport(jsonStr: String): InspectionReport {
    val obj = JSONObject(jsonStr)
    if (obj.has("error") && !obj.has("mix_files")) {
        return InspectionReport(
            rootDir = "",
            skirmishReady = false,
            campaignReady = false,
            mixFiles = emptyList(),
            nestedArchives = emptyList(),
            rules = null,
            art = null,
            csf = null,
            mapNames = emptyList(),
            themeTracks = emptyList(),
            tauntCount = 0,
            warnings = emptyList(),
            rawError = obj.optString("error")
        )
    }

    val mixFiles = obj.optJSONArray("mix_files")?.let { arr ->
        (0 until arr.length()).map { i ->
            val m = arr.getJSONObject(i)
            MixStatus(
                filename = m.optString("filename"),
                status = m.optString("status"),
                sizeBytes = m.optLong("size_bytes"),
                encrypted = m.optBoolean("encrypted"),
                hasChecksum = m.optBoolean("has_checksum"),
                entryCount = m.optInt("entry_count"),
                error = if (m.isNull("error")) null else m.optString("error")
            )
        }
    } ?: emptyList()

    val nested = obj.optJSONArray("nested_archives")?.let { arr ->
        (0 until arr.length()).map { i ->
            val n = arr.getJSONObject(i)
            NestedMixStatus(
                parent = n.optString("parent"),
                name = n.optString("name"),
                sizeBytes = n.optLong("size_bytes"),
                encrypted = if (n.isNull("encrypted")) null else n.optBoolean("encrypted"),
                entryCount = if (n.isNull("entry_count")) null else n.optInt("entry_count")
            )
        }
    } ?: emptyList()

    val rules = obj.optJSONObject("rules")?.let { r ->
        RulesSummary(
            sizeBytes = r.optInt("size_bytes"),
            totalSections = r.optInt("total_sections"),
            rulesName = if (r.isNull("rules_name")) null else r.optString("rules_name"),
            countries = r.optJSONArray("countries").toStringList(),
            sides = r.optJSONArray("sides").toStringList(),
            infantryCount = r.optInt("infantry_count"),
            vehicleCount = r.optInt("vehicle_count"),
            aircraftCount = r.optInt("aircraft_count"),
            buildingCount = r.optInt("building_count"),
            superweaponCount = r.optInt("superweapon_count"),
            warheadCount = r.optInt("warhead_count"),
            animationCount = r.optInt("animation_count"),
            overlayCount = r.optInt("overlay_count"),
            voxelAnimCount = r.optInt("voxel_anim_count")
        )
    }

    val art = obj.optJSONObject("art")?.let { a ->
        ArtSummary(
            sizeBytes = a.optInt("size_bytes"),
            totalSections = a.optInt("total_sections")
        )
    }

    val csf = obj.optJSONObject("csf")?.let { c ->
        CsfSummary(
            sizeBytes = c.optInt("size_bytes"),
            version = c.optInt("version"),
            labelCount = c.optInt("label_count"),
            stringCount = c.optInt("string_count"),
            languageId = c.optInt("language_id"),
            languageName = c.optString("language_name")
        )
    }

    return InspectionReport(
        rootDir = obj.optString("root_dir"),
        skirmishReady = obj.optBoolean("skirmish_ready"),
        campaignReady = obj.optBoolean("campaign_ready"),
        mixFiles = mixFiles,
        nestedArchives = nested,
        rules = rules,
        art = art,
        csf = csf,
        mapNames = obj.optJSONArray("map_names").toStringList(),
        themeTracks = obj.optJSONArray("theme_tracks").toStringList(),
        tauntCount = obj.optInt("taunt_count"),
        warnings = obj.optJSONArray("warnings").toStringList()
    )
}

private fun JSONArray?.toStringList(): List<String> {
    if (this == null) return emptyList()
    return (0 until length()).map { optString(it) }
}
