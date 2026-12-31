package com.reborn.ra2

import android.graphics.Bitmap
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

private val P3Bg = Color(0xFF080C12)
private val P3Panel = Color(0xFF131A22)
private val P3Border = Color(0xFF263241)
private val P3Text = Color(0xFFE6EDF3)
private val P3Muted = Color(0xFF8B98A5)
private val P3Amber = Color(0xFFD99B26)
private val P3Red = Color(0xFFC83E3B)
private val P3Green = Color(0xFF3FB950)
private val P3Blue = Color(0xFF3B82F6)

private val HOUSE_OPTIONS = listOf(
    "allies" to ("حلفاء" to Color(0xFF367EE8)),
    "soviet" to ("سوفييت" to Color(0xFFD6302C)),
    "gold" to ("محايد" to Color(0xFFE6B22C)),
    "libya" to ("ليبيا" to Color(0xFF3EBA4E)),
    "yuri" to ("يوري" to Color(0xFFA448D6)),
    "iraq" to ("العراق" to Color(0xFFE87A22))
)

@Composable
fun VoxelViewerScreen(assetDir: String) {
    var presets by remember { mutableStateOf<List<VoxelPreset>>(emptyList()) }
    var selectedVxl by remember { mutableStateOf("mtnk.vxl") }
    var selectedPal by remember { mutableStateOf("unittem.pal") }
    var houseColor by remember { mutableStateOf("allies") }
    var bodyFacing by remember { mutableIntStateOf(6) }
    var turretFacing by remember { mutableIntStateOf(10) }
    var zoom by remember { mutableFloatStateOf(1.15f) }
    var autoRotate by remember { mutableStateOf(false) }

    var bitmap by remember { mutableStateOf<Bitmap?>(null) }
    var meta by remember { mutableStateOf<JSONObject?>(null) }
    var errorText by remember { mutableStateOf<String?>(null) }
    var isLoading by remember { mutableStateOf(false) }

    LaunchedEffect(assetDir) {
        val loaded = withContext(Dispatchers.IO) {
            NativeBridge.loadVoxelPresets(assetDir)
        }
        presets = loaded
        if (loaded.isNotEmpty() && loaded.none { it.vxlName == selectedVxl }) {
            selectedVxl = loaded.first().vxlName
        }
    }

    LaunchedEffect(autoRotate) {
        while (autoRotate && isActive) {
            delay(140)
            bodyFacing = (bodyFacing + 1) % 32
            turretFacing = (turretFacing + 2) % 32
        }
    }

    LaunchedEffect(assetDir, selectedVxl, selectedPal, houseColor, bodyFacing, turretFacing, zoom) {
        isLoading = true
        val res = withContext(Dispatchers.IO) {
            NativeBridge.renderVoxel(
                assetDir = assetDir,
                vxlName = selectedVxl,
                palName = selectedPal,
                bodyFacing = bodyFacing,
                turretFacing = turretFacing,
                houseName = houseColor,
                zoom = zoom,
                width = 440,
                height = 340
            )
        }
        bitmap = res.bitmap
        errorText = res.error
        meta = runCatching {
            if (res.metadataJson.isNotBlank()) JSONObject(res.metadataJson) else null
        }.getOrNull()
        isLoading = false
    }

    Row(modifier = Modifier.fillMaxSize().padding(12.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        // Left vehicle list from conquer.mix
        Surface(
            color = P3Panel,
            border = BorderStroke(1.dp, P3Border),
            shape = RoundedCornerShape(6.dp),
            modifier = Modifier.width(235.dp).fillMaxHeight()
        ) {
            Column(modifier = Modifier.fillMaxSize()) {
                Text(
                    text = "المركبات داخل conquer.mix (${presets.size})",
                    fontSize = 11.sp,
                    fontWeight = FontWeight.Bold,
                    color = P3Amber,
                    modifier = Modifier.padding(horizontal = 10.dp, vertical = 8.dp)
                )
                HorizontalDivider(color = P3Border)
                LazyColumn(
                    modifier = Modifier.fillMaxSize().padding(6.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp)
                ) {
                    items(presets) { preset ->
                        val active = preset.vxlName == selectedVxl
                        Surface(
                            onClick = { selectedVxl = preset.vxlName },
                            color = if (active) P3Amber.copy(alpha = 0.16f) else Color.Transparent,
                            border = if (active) BorderStroke(1.dp, P3Amber) else null,
                            shape = RoundedCornerShape(4.dp)
                        ) {
                            Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 9.dp, vertical = 7.dp)) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.SpaceBetween
                                ) {
                                    Text(
                                        text = preset.label,
                                        fontSize = 11.sp,
                                        fontWeight = if (active) FontWeight.Bold else FontWeight.Normal,
                                        color = if (active) P3Amber else P3Text
                                    )
                                    Text(preset.vxlName, fontFamily = FontFamily.Monospace, fontSize = 9.sp, color = P3Muted)
                                }
                                val tags = buildList {
                                    if (preset.hasTurret) add("TUR")
                                    if (preset.hasBarrel) add("BARL")
                                    if (preset.hasHva) add("HVA")
                                }.joinToString(" · ")
                                if (tags.isNotEmpty()) {
                                    Text(tags, fontFamily = FontFamily.Monospace, fontSize = 9.sp, color = P3Green)
                                }
                            }
                        }
                    }
                }
            }
        }

        // Main viewport & controls
        Column(modifier = Modifier.weight(1f).fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                    HOUSE_OPTIONS.forEach { (key, info) ->
                        val (label, swatch) = info
                        val active = houseColor == key
                        OutlinedButton(
                            onClick = { houseColor = key },
                            border = BorderStroke(1.dp, if (active) P3Amber else P3Border),
                            shape = RoundedCornerShape(4.dp),
                            contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 8.dp, vertical = 4.dp)
                        ) {
                            Box(modifier = Modifier.size(9.dp).background(swatch, RoundedCornerShape(2.dp)))
                            Spacer(modifier = Modifier.width(5.dp))
                            Text(label, fontSize = 10.sp, color = if (active) P3Amber else P3Text)
                        }
                    }
                }

                OutlinedButton(
                    onClick = { autoRotate = !autoRotate },
                    border = BorderStroke(1.dp, if (autoRotate) P3Green else P3Border),
                    shape = RoundedCornerShape(4.dp),
                    contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 10.dp, vertical = 4.dp)
                ) {
                    Icon(
                        if (autoRotate) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                        contentDescription = null,
                        modifier = Modifier.size(14.dp),
                        tint = if (autoRotate) P3Green else P3Text
                    )
                    Spacer(modifier = Modifier.width(4.dp))
                    Text(if (autoRotate) "إيقاف الدوران" else "دوران تلقائي", fontSize = 10.sp)
                }
            }

            Surface(
                color = P3Bg,
                border = BorderStroke(1.dp, P3Border),
                shape = RoundedCornerShape(6.dp),
                modifier = Modifier.weight(1f).fillMaxWidth()
            ) {
                Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    if (isLoading && bitmap == null) {
                        CircularProgressIndicator(color = P3Amber)
                    } else if (bitmap != null) {
                        val img = remember(bitmap) { bitmap!!.asImageBitmap() }
                        Image(
                            bitmap = img,
                            contentDescription = selectedVxl,
                            filterQuality = FilterQuality.None,
                            contentScale = ContentScale.Fit,
                            modifier = Modifier.fillMaxSize().padding(8.dp)
                        )
                    } else {
                        Text(errorText ?: "اختر مركبة من القائمة", fontSize = 12.sp, color = P3Muted)
                    }

                    meta?.let { m ->
                        Surface(
                            color = P3Panel.copy(alpha = 0.85f),
                            border = BorderStroke(1.dp, P3Border),
                            shape = RoundedCornerShape(4.dp),
                            modifier = Modifier.align(Alignment.TopStart).padding(10.dp)
                        ) {
                            Text(
                                text = "voxels: ${m.optInt("total_voxels")} · limbs: ${m.optInt("limb_count")} · HVA: ${m.optInt("hva_frames")} frames" +
                                    if (m.optBoolean("has_turret")) " · turret" else "" +
                                    if (m.optBoolean("has_barrel")) " · barrel" else "",
                                fontFamily = FontFamily.Monospace,
                                fontSize = 10.sp,
                                color = P3Muted,
                                modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp)
                            )
                        }
                    }

                    Row(
                        modifier = Modifier.align(Alignment.BottomEnd).padding(8.dp),
                        horizontalArrangement = Arrangement.spacedBy(4.dp)
                    ) {
                        listOf("unittem.pal", "unitsno.pal", "uniturb.pal").forEach { pal ->
                            val active = selectedPal == pal
                            Surface(
                                onClick = { selectedPal = pal },
                                color = if (active) P3Amber.copy(alpha = 0.2f) else P3Panel.copy(alpha = 0.85f),
                                border = BorderStroke(1.dp, if (active) P3Amber else P3Border),
                                shape = RoundedCornerShape(4.dp)
                            ) {
                                Text(
                                    text = pal.removeSuffix(".pal"),
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 9.sp,
                                    color = if (active) P3Amber else P3Muted,
                                    modifier = Modifier.padding(horizontal = 7.dp, vertical = 4.dp)
                                )
                            }
                        }
                    }
                }
            }

            Surface(
                color = P3Panel,
                border = BorderStroke(1.dp, P3Border),
                shape = RoundedCornerShape(6.dp)
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp),
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text("اتجاه الهيكل: $bodyFacing / 31", fontFamily = FontFamily.Monospace, fontSize = 10.sp, color = P3Text)
                        Slider(
                            value = bodyFacing.toFloat(),
                            onValueChange = { autoRotate = false; bodyFacing = it.toInt() },
                            valueRange = 0f..31f,
                            colors = SliderDefaults.colors(thumbColor = P3Amber, activeTrackColor = P3Amber, inactiveTrackColor = P3Border)
                        )
                    }
                    Column(modifier = Modifier.weight(1f)) {
                        Text("اتجاه البرج: $turretFacing / 31", fontFamily = FontFamily.Monospace, fontSize = 10.sp, color = P3Text)
                        Slider(
                            value = turretFacing.toFloat(),
                            onValueChange = { autoRotate = false; turretFacing = it.toInt() },
                            valueRange = 0f..31f,
                            colors = SliderDefaults.colors(thumbColor = P3Blue, activeTrackColor = P3Blue, inactiveTrackColor = P3Border)
                        )
                    }
                    Column(modifier = Modifier.width(120.dp)) {
                        Text("تكبير: ${(zoom * 100).toInt()}%", fontFamily = FontFamily.Monospace, fontSize = 10.sp, color = P3Muted)
                        Slider(
                            value = zoom,
                            onValueChange = { zoom = it },
                            valueRange = 0.6f..2.2f,
                            colors = SliderDefaults.colors(thumbColor = P3Green, activeTrackColor = P3Green, inactiveTrackColor = P3Border)
                        )
                    }
                }
            }
        }
    }
}

private const val SIM_MAP_W = 36
private const val SIM_MAP_H = 22
private const val SIM_RENDER_W = 720
private const val SIM_RENDER_H = 440

@Composable
fun SimScreen(assetDir: String) {
    val scope = rememberCoroutineScope()
    var running by remember { mutableStateOf(true) }
    var ticksPerFrame by remember { mutableIntStateOf(1) }
    var snapshot by remember { mutableStateOf<JSONObject?>(null) }
    var frameBitmap by remember { mutableStateOf<Bitmap?>(null) }
    var selectedUnitId by remember { mutableStateOf<Int?>(null) }
    var attackMoveMode by remember { mutableStateOf(false) }
    var canvasSize by remember { mutableStateOf(IntSize(SIM_RENDER_W, SIM_RENDER_H)) }
    var statusNotice by remember { mutableStateOf("اضغط وحدة زرقاء لتحديدها، ثم اضغط الخريطة للتحريك أو الهجوم") }

    suspend fun refreshFrame() {
        val sel = selectedUnitId?.let { setOf(it) } ?: emptySet()
        val bmp = withContext(Dispatchers.IO) {
            NativeBridge.renderSimFrame(SIM_RENDER_W, SIM_RENDER_H, sel)
        }
        if (bmp != null) frameBitmap = bmp
    }

    suspend fun restartSim() {
        selectedUnitId = null
        val json = withContext(Dispatchers.IO) {
            NativeBridge.simStart(assetDir, SIM_MAP_W, SIM_MAP_H, 0x2026_0301L)
        }
        snapshot = runCatching { JSONObject(json) }.getOrNull()
        refreshFrame()
        statusNotice = if (snapshot?.optBoolean("rules_loaded") == true) {
            "محاكاة حتمية فعّالة باستخدام إحصائيات rules.ini الأصلية"
        } else {
            "محاكاة حتمية فعّالة (تم استخدام القيم المرجعية)"
        }
    }

    LaunchedEffect(assetDir) {
        restartSim()
    }

    DisposableEffect(Unit) {
        onDispose {
            NativeBridge.simStop()
        }
    }

    LaunchedEffect(running, ticksPerFrame) {
        while (running && isActive) {
            val json = withContext(Dispatchers.IO) {
                NativeBridge.simStep(ticksPerFrame)
            }
            snapshot = runCatching { JSONObject(json) }.getOrNull()
            refreshFrame()
            delay(66L) // ~15 FPS matching classic RA2 normal simulation cadence
        }
    }

    fun sendCmd(json: JSONObject, note: String) {
        scope.launch {
            val ok = withContext(Dispatchers.IO) {
                NativeBridge.simCommand(json.toString())
            }
            statusNotice = if (ok) note else "الموارد أو المبنى المطلوب غير متاح حالياً"
            refreshFrame()
        }
    }

    Column(modifier = Modifier.fillMaxSize()) {
        // Top telemetry / HUD strip
        val snap = snapshot
        val credits = snap?.optInt("credits") ?: 0
        val pOut = snap?.optInt("power_out") ?: 0
        val pIn = snap?.optInt("power_in") ?: 0
        val tick = snap?.optInt("tick") ?: 0
        val hashShort = snap?.optString("state_hash")?.take(8) ?: "--------"
        val pUnits = snap?.optInt("player_units") ?: 0
        val aiUnits = snap?.optInt("ai_units") ?: 0
        val winner = if (snap != null && !snap.isNull("winner")) snap.optInt("winner") else -1

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(P3Panel)
                .padding(horizontal = 14.dp, vertical = 7.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("$ $credits", fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold, fontSize = 13.sp, color = P3Amber)
                Text(
                    text = "الطاقة $pOut/$pIn",
                    fontFamily = FontFamily.Monospace,
                    fontSize = 11.sp,
                    color = if (pOut >= pIn) P3Green else P3Red
                )
                Text("Tick $tick", fontFamily = FontFamily.Monospace, fontSize = 11.sp, color = P3Muted)
                Text("Hash $hashShort", fontFamily = FontFamily.Monospace, fontSize = 10.sp, color = P3Muted)
                Text("أزرق:$pUnits · أحمر:$aiUnits", fontSize = 11.sp, color = P3Text)
            }

            Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = { running = !running }, modifier = Modifier.size(32.dp)) {
                    Icon(if (running) Icons.Rounded.Pause else Icons.Rounded.PlayArrow, contentDescription = null, tint = P3Amber)
                }
                IconButton(
                    onClick = {
                        running = false
                        scope.launch {
                            val json = withContext(Dispatchers.IO) { NativeBridge.simStep(1) }
                            snapshot = runCatching { JSONObject(json) }.getOrNull()
                            refreshFrame()
                        }
                    },
                    modifier = Modifier.size(32.dp)
                ) {
                    Icon(Icons.Rounded.SkipNext, contentDescription = "خطوة", tint = P3Text)
                }
                OutlinedButton(
                    onClick = { ticksPerFrame = if (ticksPerFrame == 1) 2 else 1 },
                    border = BorderStroke(1.dp, P3Border),
                    shape = RoundedCornerShape(4.dp),
                    contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 8.dp, vertical = 2.dp)
                ) {
                    Text("${ticksPerFrame}x", fontFamily = FontFamily.Monospace, fontSize = 10.sp, color = P3Amber)
                }
                IconButton(onClick = { scope.launch { restartSim() } }, modifier = Modifier.size(32.dp)) {
                    Icon(Icons.Rounded.Refresh, contentDescription = "إعادة", tint = P3Muted)
                }
            }
        }
        HorizontalDivider(color = P3Border)

        Row(modifier = Modifier.fillMaxSize().padding(10.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            // Interactive battlefield canvas
            Surface(
                color = P3Bg,
                border = BorderStroke(1.dp, P3Border),
                shape = RoundedCornerShape(6.dp),
                modifier = Modifier.weight(1f).fillMaxHeight()
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .onSizeChanged { canvasSize = it }
                        .pointerInput(selectedUnitId, attackMoveMode, snap) {
                            detectTapGestures { offset ->
                                if (canvasSize.width <= 0 || canvasSize.height <= 0) return@detectTapGestures
                                val cw = canvasSize.width.toFloat()
                                val ch = canvasSize.height.toFloat()
                                val bmpAspect = SIM_RENDER_W.toFloat() / SIM_RENDER_H.toFloat()
                                val viewAspect = cw / ch
                                val drawW: Float
                                val drawH: Float
                                val padX: Float
                                val padY: Float
                                if (viewAspect > bmpAspect) {
                                    drawH = ch
                                    drawW = ch * bmpAspect
                                    padX = (cw - drawW) / 2f
                                    padY = 0f
                                } else {
                                    drawW = cw
                                    drawH = cw / bmpAspect
                                    padX = 0f
                                    padY = (ch - drawH) / 2f
                                }
                                // Rust sim renderer uses integer tile = min(720/36, 440/22) = 20px, centered
                                val normX = ((offset.x - padX) / drawW).coerceIn(0f, 0.9999f)
                                val normY = ((offset.y - padY) / drawH).coerceIn(0f, 0.9999f)
                                val cx = (normX * SIM_MAP_W).toInt().coerceIn(0, SIM_MAP_W - 1)
                                val cy = (normY * SIM_MAP_H).toInt().coerceIn(0, SIM_MAP_H - 1)

                                val unitsArr = snapshot?.optJSONArray("units_summary") ?: JSONArray()
                                val selId = selectedUnitId
                                if (selId != null) {
                                    val cmd = JSONObject().apply {
                                        put("cmd", if (attackMoveMode) "attack_move" else "move")
                                        put("unit_ids", JSONArray(listOf(selId)))
                                        put("cell_x", cx)
                                        put("cell_y", cy)
                                    }
                                    sendCmd(
                                        cmd,
                                        if (attackMoveMode) "أمر هجوم-وتحرك إلى ($cx,$cy)" else "أمر تحرك إلى ($cx,$cy)"
                                    )
                                } else {
                                    // Select first friendly combat unit (skip harvester if combat exists)
                                    var picked: Int? = null
                                    for (i in 0 until unitsArr.length()) {
                                        val u = unitsArr.getJSONObject(i)
                                        if (u.optInt("owner") == 0 && u.optString("code") != "CMIN") {
                                            picked = u.optInt("id")
                                            break
                                        }
                                    }
                                    if (picked == null) {
                                        for (i in 0 until unitsArr.length()) {
                                            val u = unitsArr.getJSONObject(i)
                                            if (u.optInt("owner") == 0) {
                                                picked = u.optInt("id")
                                                break
                                            }
                                        }
                                    }
                                    selectedUnitId = picked
                                    statusNotice = if (picked != null) {
                                        "تم تحديد الوحدة #$picked — اضغط الآن على الخريطة لإعطاء أمر"
                                    } else {
                                        "لا توجد وحدات متاحة للتحديد"
                                    }
                                }
                            }
                        },
                    contentAlignment = Alignment.Center
                ) {
                    val bmp = frameBitmap
                    if (bmp != null) {
                        val img = remember(bmp) { bmp.asImageBitmap() }
                        Image(
                            bitmap = img,
                            contentDescription = "RTS Simulation Battlefield",
                            filterQuality = FilterQuality.None,
                            contentScale = ContentScale.Fit,
                            modifier = Modifier.fillMaxSize()
                        )
                    } else {
                        CircularProgressIndicator(color = P3Amber)
                    }

                    if (winner == 0 || winner == 1) {
                        Surface(
                            color = P3Bg.copy(alpha = 0.88f),
                            border = BorderStroke(2.dp, if (winner == 0) P3Green else P3Red),
                            shape = RoundedCornerShape(8.dp)
                        ) {
                            Column(
                                modifier = Modifier.padding(20.dp),
                                horizontalAlignment = Alignment.CenterHorizontally
                            ) {
                                Text(
                                    text = if (winner == 0) "انتصار!" else "هزيمة!",
                                    fontSize = 20.sp,
                                    fontWeight = FontWeight.Bold,
                                    color = if (winner == 0) P3Green else P3Red
                                )
                                Spacer(modifier = Modifier.height(8.dp))
                                Button(
                                    onClick = { scope.launch { restartSim() } },
                                    colors = ButtonDefaults.buttonColors(containerColor = P3Amber, contentColor = P3Bg)
                                ) {
                                    Text("جولة جديدة")
                                }
                            }
                        }
                    }

                    Surface(
                        color = P3Panel.copy(alpha = 0.85f),
                        shape = RoundedCornerShape(4.dp),
                        modifier = Modifier.align(Alignment.BottomStart).padding(8.dp)
                    ) {
                        Text(statusNotice, fontSize = 10.sp, color = P3Muted, modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp))
                    }
                }
            }

            // Right compact tactical command sidebar
            Surface(
                color = P3Panel,
                border = BorderStroke(1.dp, P3Border),
                shape = RoundedCornerShape(6.dp),
                modifier = Modifier.width(196.dp).fillMaxHeight()
            ) {
                Column(
                    modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(10.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    Text("أوامر الوحدة", fontSize = 11.sp, fontWeight = FontWeight.Bold, color = P3Amber)
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        OutlinedButton(
                            onClick = { attackMoveMode = !attackMoveMode },
                            border = BorderStroke(1.dp, if (attackMoveMode) P3Red else P3Border),
                            shape = RoundedCornerShape(4.dp),
                            modifier = Modifier.weight(1f),
                            contentPadding = androidx.compose.foundation.layout.PaddingValues(vertical = 4.dp)
                        ) {
                            Text(if (attackMoveMode) "هجوم" else "تحرك", fontSize = 10.sp, color = if (attackMoveMode) P3Red else P3Text)
                        }
                        OutlinedButton(
                            onClick = {
                                val allFriendly = JSONArray()
                                val arr = snapshot?.optJSONArray("units_summary") ?: JSONArray()
                                for (i in 0 until arr.length()) {
                                    val u = arr.getJSONObject(i)
                                    if (u.optInt("owner") == 0 && u.optString("code") != "CMIN") {
                                        allFriendly.put(u.optInt("id"))
                                    }
                                }
                                if (allFriendly.length() > 0) {
                                    sendCmd(
                                        JSONObject().apply {
                                            put("cmd", "attack_move")
                                            put("unit_ids", allFriendly)
                                            put("cell_x", SIM_MAP_W - 6)
                                            put("cell_y", SIM_MAP_H - 6)
                                        },
                                        "هجوم شامل على قاعدة العدو"
                                    )
                                }
                            },
                            border = BorderStroke(1.dp, P3Amber),
                            shape = RoundedCornerShape(4.dp),
                            modifier = Modifier.weight(1f),
                            contentPadding = androidx.compose.foundation.layout.PaddingValues(vertical = 4.dp)
                        ) {
                            Text("هجوم شامل", fontSize = 10.sp, color = P3Amber)
                        }
                    }

                    HorizontalDivider(color = P3Border)
                    Text("تدريب الوحدات", fontSize = 11.sp, fontWeight = FontWeight.Bold, color = P3Amber)
                    val infProd = snap?.optString("infantry_prod").orEmpty()
                    val vehProd = snap?.optString("vehicle_prod").orEmpty()
                    if (infProd.isNotBlank() && infProd != "null") {
                        Text("مشاة: $infProd (${snap?.optInt("infantry_pct")}%)", fontFamily = FontFamily.Monospace, fontSize = 9.sp, color = P3Green)
                    }
                    if (vehProd.isNotBlank() && vehProd != "null") {
                        Text("مركبات: $vehProd (${snap?.optInt("vehicle_pct")}%)", fontFamily = FontFamily.Monospace, fontSize = 9.sp, color = P3Green)
                    }
                    SimActionButton("GI (E1)", "E1") { sendCmd(JSONObject().put("cmd", "train").put("code", "E1"), "جارٍ تدريب GI") }
                    SimActionButton("Grizzly Tank", "MTNK") { sendCmd(JSONObject().put("cmd", "train").put("code", "MTNK"), "جارٍ تصنيع Grizzly") }
                    SimActionButton("Harvester", "CMIN") { sendCmd(JSONObject().put("cmd", "train").put("code", "CMIN"), "جارٍ تصنيع حاصدة") }

                    HorizontalDivider(color = P3Border)
                    Text("بناء المنشآت", fontSize = 11.sp, fontWeight = FontWeight.Bold, color = P3Amber)
                    SimActionButton("Power Plant", "POWR") { sendCmd(JSONObject().put("cmd", "build").put("code", "POWR"), "تم بناء محطة طاقة") }
                    SimActionButton("Refinery", "REFN") { sendCmd(JSONObject().put("cmd", "build").put("code", "REFN"), "تم بناء مصفاة") }
                    SimActionButton("War Factory", "WEAP") { sendCmd(JSONObject().put("cmd", "build").put("code", "WEAP"), "تم بناء مصنع دبابات") }
                    SimActionButton("Pillbox", "DEFN") { sendCmd(JSONObject().put("cmd", "build").put("code", "DEFN"), "تم بناء دفاع Pillbox") }

                    selectedUnitId?.let { id ->
                        HorizontalDivider(color = P3Border)
                        val arr = snapshot?.optJSONArray("units_summary") ?: JSONArray()
                        for (i in 0 until arr.length()) {
                            val u = arr.getJSONObject(i)
                            if (u.optInt("id") == id) {
                                Text("المحددة: ${u.optString("label")} #$id", fontSize = 10.sp, fontWeight = FontWeight.Bold, color = P3Text)
                                Text(
                                    "HP ${u.optInt("hp")}/${u.optInt("max_hp")} · ${u.optString("armor")} · ${u.optString("weapon")}",
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 9.sp,
                                    color = P3Muted
                                )
                                break
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun SimActionButton(label: String, code: String, onClick: () -> Unit) {
    Surface(
        onClick = onClick,
        color = P3Bg,
        border = BorderStroke(1.dp, P3Border),
        shape = RoundedCornerShape(4.dp),
        modifier = Modifier.fillMaxWidth()
    ) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically
        ) {
            Text(label, fontSize = 11.sp, color = P3Text)
            Text(code, fontFamily = FontFamily.Monospace, fontSize = 9.sp, color = P3Amber)
        }
    }
}
