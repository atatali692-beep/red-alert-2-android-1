package com.reborn.ra2

import android.content.Context
import android.graphics.Bitmap
import android.media.MediaPlayer
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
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
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.Stop
import androidx.compose.material.icons.rounded.VolumeOff
import androidx.compose.material.icons.rounded.VolumeUp
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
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
import androidx.compose.ui.platform.LocalContext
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
import java.io.File

private val P4Bg = Color(0xFF080C12)
private val P4Panel = Color(0xFF131A22)
private val P4Border = Color(0xFF263241)
private val P4Text = Color(0xFFE6EDF3)
private val P4Muted = Color(0xFF8B98A5)
private val P4Amber = Color(0xFFD99B26)
private val P4Red = Color(0xFFC83E3B)
private val P4Green = Color(0xFF3FB950)

private const val PLAY_RENDER_W = 800
private const val PLAY_RENDER_H = 480
private const val MINIMAP_SIZE = 156

private data class CameoSlot(
    val code: String,
    val label: String,
    val iconFile: String,
    val isBuilding: Boolean
)

private val SIDEBAR_UNITS = listOf(
    CameoSlot("E1", "GI", "giicon.shp", false),
    CameoSlot("MTNK", "Grizzly", "mtnkicon.shp", false),
    CameoSlot("CMIN", "Miner", "cminicon.shp", false)
)

private val SIDEBAR_BUILDINGS = listOf(
    CameoSlot("POWR", "Power", "powricon.shp", true),
    CameoSlot("REFN", "Refinery", "refnicon.shp", true),
    CameoSlot("WEAP", "Factory", "weapicon.shp", true),
    CameoSlot("DEFN", "Pillbox", "pillicon.shp", true)
)

/** Helper writing decoded canonical PCM16 WAV bytes into app cache and playing via MediaPlayer. */
private fun playDecodedWavBytes(
    context: Context,
    cacheKey: String,
    wavBytes: ByteArray,
    existingPlayer: MediaPlayer?,
    onFinished: (() -> Unit)? = null
): MediaPlayer? = runCatching {
    existingPlayer?.run {
        if (isPlaying) stop()
        release()
    }
    val safeName = cacheKey.replace(Regex("[^a-zA-Z0-9._-]"), "_")
    val tempFile = File(context.cacheDir, "ra2_audio_$safeName.wav")
    tempFile.writeBytes(wavBytes)
    MediaPlayer().apply {
        setDataSource(tempFile.absolutePath)
        setOnCompletionListener {
            onFinished?.invoke()
        }
        prepare()
        start()
    }
}.getOrNull()

@Composable
fun ClassicPlayScreen(assetDir: String, availableMaps: List<String>) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    val quickMaps = remember(availableMaps) {
        val preferred = listOf("mp03t4.map", "mp01t2.map", "mp06t2.map", "mp02s2.map")
        val found = preferred.filter { p -> availableMaps.any { it.equals(p, ignoreCase = true) } }
        listOf("__arena__") + found
    }

    var selectedMap by remember { mutableStateOf(quickMaps.first()) }
    var running by remember { mutableStateOf(true) }
    var ticksPerFrame by remember { mutableIntStateOf(1) }
    var muted by remember { mutableStateOf(false) }
    var attackMoveMode by remember { mutableStateOf(false) }
    var snapshot by remember { mutableStateOf<JSONObject?>(null) }
    var frameBitmap by remember { mutableStateOf<Bitmap?>(null) }
    var minimapBitmap by remember { mutableStateOf<Bitmap?>(null) }
    var selectedUnitIds by remember { mutableStateOf<Set<Int>>(emptySet()) }
    var canvasSize by remember { mutableStateOf(IntSize(PLAY_RENDER_W, PLAY_RENDER_H)) }
    var statusNotice by remember { mutableStateOf("اختر خريطة أو استخدم الشريط الجانبي الأصلي (Cameos) للبناء والقيادة") }

    val cameoCache = remember { mutableStateMapOf<String, Bitmap>() }
    val sfxCache = remember { mutableStateMapOf<String, ByteArray>() }
    var sfxPlayer by remember { mutableStateOf<MediaPlayer?>(null) }

    fun playSfx(name: String) {
        if (muted) return
        val cached = sfxCache[name]
        if (cached != null) {
            sfxPlayer = playDecodedWavBytes(context, "sfx_$name", cached, sfxPlayer)
            return
        }
        scope.launch {
            val wav = withContext(Dispatchers.IO) {
                NativeBridge.decodeAudioWav(assetDir, "audio", name)
            }
            if (wav != null && wav.size > 44) {
                sfxCache[name] = wav
                if (!muted) {
                    sfxPlayer = playDecodedWavBytes(context, "sfx_$name", wav, sfxPlayer)
                }
            }
        }
    }

    // Load real 60x48 cameo.mix icons on entry
    LaunchedEffect(assetDir) {
        val loaded = withContext(Dispatchers.IO) {
            buildMap {
                for (slot in SIDEBAR_UNITS + SIDEBAR_BUILDINGS) {
                    val bmp = NativeBridge.decodeCameoIcon(assetDir, slot.iconFile)
                    if (bmp != null) {
                        put(slot.code, bmp)
                    }
                }
            }
        }
        cameoCache.putAll(loaded)
    }

    suspend fun refreshVisuals() {
        val (mainBmp, miniBmp) = withContext(Dispatchers.IO) {
            Pair(
                NativeBridge.renderSimFrame(PLAY_RENDER_W, PLAY_RENDER_H, selectedUnitIds),
                NativeBridge.renderSimMinimap(MINIMAP_SIZE, MINIMAP_SIZE, selectedUnitIds)
            )
        }
        if (mainBmp != null) frameBitmap = mainBmp
        if (miniBmp != null) minimapBitmap = miniBmp
    }

    suspend fun startMatch(mapKey: String) {
        selectedUnitIds = emptySet()
        val json = withContext(Dispatchers.IO) {
            if (mapKey == "__arena__") {
                NativeBridge.simStart(assetDir, 40, 24, 0x2026_0401L)
            } else {
                NativeBridge.simStartMap(assetDir, mapKey, 0x2026_0401L)
            }
        }
        snapshot = runCatching { JSONObject(json) }.getOrNull()
        refreshVisuals()
        statusNotice = if (mapKey == "__arena__") {
            "ساحة مناوشة سريعة (rules.ini حقيقية)"
        } else {
            "تم تحميل تضاريس ونقاط بداية $mapKey من multi.mix"
        }
    }

    LaunchedEffect(assetDir, selectedMap) {
        startMatch(selectedMap)
    }

    DisposableEffect(Unit) {
        onDispose {
            sfxPlayer?.run { if (isPlaying) stop(); release() }
            NativeBridge.simStop()
        }
    }

    LaunchedEffect(running, ticksPerFrame) {
        while (running && isActive) {
            val json = withContext(Dispatchers.IO) {
                NativeBridge.simStep(ticksPerFrame)
            }
            snapshot = runCatching { JSONObject(json) }.getOrNull()
            refreshVisuals()
            delay(66L)
        }
    }

    fun sendCmd(json: JSONObject, note: String, sfx: String = "uclick.wav") {
        scope.launch {
            val ok = withContext(Dispatchers.IO) {
                NativeBridge.simCommand(json.toString())
            }
            if (ok) {
                playSfx(sfx)
                statusNotice = note
            } else {
                statusNotice = "الأمر غير متاح (تحقق من الرصيد أو المباني)"
            }
            refreshVisuals()
        }
    }

    val snap = snapshot
    val mapW = (snap?.optInt("map_width") ?: 40).coerceAtLeast(1)
    val mapH = (snap?.optInt("map_height") ?: 24).coerceAtLeast(1)
    val credits = snap?.optInt("credits") ?: 0
    val pOut = snap?.optInt("power_out") ?: 0
    val pIn = snap?.optInt("power_in") ?: 0
    val lowPower = pOut < pIn
    val tick = snap?.optInt("tick") ?: 0
    val hashShort = snap?.optString("state_hash")?.take(8) ?: "--------"
    val winner = if (snap != null && !snap.isNull("winner")) snap.optInt("winner") else -1

    Column(modifier = Modifier.fillMaxSize()) {
        // Top HUD Strip
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(P4Panel)
                .padding(horizontal = 12.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                modifier = Modifier.horizontalScroll(rememberScrollState())
            ) {
                Text("$ $credits", fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold, fontSize = 14.sp, color = P4Amber)
                Text(
                    text = if (lowPower) "⚡ طاقة منخفضة $pOut/$pIn" else "⚡ $pOut/$pIn",
                    fontFamily = FontFamily.Monospace,
                    fontSize = 11.sp,
                    fontWeight = if (lowPower) FontWeight.Bold else FontWeight.Normal,
                    color = if (lowPower) P4Red else P4Green
                )
                Text("Tick $tick · #$hashShort", fontFamily = FontFamily.Monospace, fontSize = 10.sp, color = P4Muted)

                Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    quickMaps.forEach { mk ->
                        val active = mk == selectedMap
                        Surface(
                            onClick = { selectedMap = mk },
                            color = if (active) P4Amber.copy(alpha = 0.2f) else P4Bg,
                            border = BorderStroke(1.dp, if (active) P4Amber else P4Border),
                            shape = RoundedCornerShape(4.dp)
                        ) {
                            Text(
                                text = if (mk == "__arena__") "ساحة" else mk.removeSuffix(".map"),
                                fontFamily = FontFamily.Monospace,
                                fontSize = 9.sp,
                                color = if (active) P4Amber else P4Muted,
                                modifier = Modifier.padding(horizontal = 7.dp, vertical = 3.dp)
                            )
                        }
                    }
                }
            }

            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                IconButton(onClick = { muted = !muted }, modifier = Modifier.size(30.dp)) {
                    Icon(
                        if (muted) Icons.Rounded.VolumeOff else Icons.Rounded.VolumeUp,
                        contentDescription = "صوت",
                        tint = if (muted) P4Red else P4Green,
                        modifier = Modifier.size(18.dp)
                    )
                }
                IconButton(onClick = { running = !running }, modifier = Modifier.size(30.dp)) {
                    Icon(if (running) Icons.Rounded.Pause else Icons.Rounded.PlayArrow, contentDescription = null, tint = P4Amber)
                }
                IconButton(
                    onClick = {
                        running = false
                        scope.launch {
                            val json = withContext(Dispatchers.IO) { NativeBridge.simStep(1) }
                            snapshot = runCatching { JSONObject(json) }.getOrNull()
                            refreshVisuals()
                        }
                    },
                    modifier = Modifier.size(30.dp)
                ) {
                    Icon(Icons.Rounded.SkipNext, contentDescription = null, tint = P4Text)
                }
                OutlinedButton(
                    onClick = { ticksPerFrame = if (ticksPerFrame == 1) 2 else 1 },
                    border = BorderStroke(1.dp, P4Border),
                    shape = RoundedCornerShape(4.dp),
                    contentPadding = PaddingValues(horizontal = 7.dp, vertical = 2.dp)
                ) {
                    Text("${ticksPerFrame}x", fontFamily = FontFamily.Monospace, fontSize = 10.sp, color = P4Amber)
                }
                IconButton(onClick = { scope.launch { startMatch(selectedMap) } }, modifier = Modifier.size(30.dp)) {
                    Icon(Icons.Rounded.Refresh, contentDescription = null, tint = P4Muted)
                }
            }
        }
        HorizontalDivider(color = P4Border)

        Row(modifier = Modifier.fillMaxSize().padding(8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            // Main tactical battlefield
            Surface(
                color = P4Bg,
                border = BorderStroke(1.dp, P4Border),
                shape = RoundedCornerShape(6.dp),
                modifier = Modifier.weight(1f).fillMaxHeight()
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .onSizeChanged { canvasSize = it }
                        .pointerInput(selectedUnitIds, attackMoveMode, mapW, mapH, snap) {
                            detectTapGestures { offset ->
                                if (canvasSize.width <= 0 || canvasSize.height <= 0) return@detectTapGestures
                                val cw = canvasSize.width.toFloat()
                                val ch = canvasSize.height.toFloat()
                                val bmpAspect = PLAY_RENDER_W.toFloat() / PLAY_RENDER_H.toFloat()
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
                                val nx = ((offset.x - padX) / drawW).coerceIn(0f, 0.9999f)
                                val ny = ((offset.y - padY) / drawH).coerceIn(0f, 0.9999f)
                                val cx = (nx * mapW).toInt().coerceIn(0, mapW - 1)
                                val cy = (ny * mapH).toInt().coerceIn(0, mapH - 1)

                                if (selectedUnitIds.isNotEmpty()) {
                                    val cmd = JSONObject().apply {
                                        put("cmd", if (attackMoveMode) "attack_move" else "move")
                                        put("unit_ids", JSONArray(selectedUnitIds.toList()))
                                        put("cell_x", cx)
                                        put("cell_y", cy)
                                    }
                                    sendCmd(
                                        cmd,
                                        if (attackMoveMode) "هجوم-وتحرك إلى ($cx,$cy)" else "تحرك إلى ($cx,$cy)",
                                        sfx = "vtanmoa.wav"
                                    )
                                } else {
                                    val arr = snapshot?.optJSONArray("units_summary") ?: JSONArray()
                                    val combat = buildSet {
                                        for (i in 0 until arr.length()) {
                                            val u = arr.getJSONObject(i)
                                            if (u.optInt("owner") == 0 && u.optString("code") != "CMIN") {
                                                add(u.optInt("id"))
                                            }
                                        }
                                    }
                                    selectedUnitIds = combat
                                    playSfx("vtana1a.wav")
                                    statusNotice = if (combat.isNotEmpty()) {
                                        "تم تحديد ${combat.size} وحدة قتالية — اضغط الخريطة أو الرادار"
                                    } else {
                                        "لا توجد وحدات قتالية حالياً"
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
                            contentDescription = "Classic RA2 Tactical Battlefield",
                            filterQuality = FilterQuality.None,
                            contentScale = ContentScale.Fit,
                            modifier = Modifier.fillMaxSize()
                        )
                    } else {
                        CircularProgressIndicator(color = P4Amber)
                    }

                    if (winner == 0 || winner == 1) {
                        Surface(
                            color = P4Bg.copy(alpha = 0.9f),
                            border = BorderStroke(2.dp, if (winner == 0) P4Green else P4Red),
                            shape = RoundedCornerShape(8.dp)
                        ) {
                            Column(modifier = Modifier.padding(20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                                Text(
                                    text = if (winner == 0) "انتصار!" else "هزيمة!",
                                    fontSize = 20.sp,
                                    fontWeight = FontWeight.Bold,
                                    color = if (winner == 0) P4Green else P4Red
                                )
                                Spacer(modifier = Modifier.height(8.dp))
                                Button(
                                    onClick = { scope.launch { startMatch(selectedMap) } },
                                    colors = ButtonDefaults.buttonColors(containerColor = P4Amber, contentColor = P4Bg)
                                ) {
                                    Text("مباراة جديدة")
                                }
                            }
                        }
                    }

                    Surface(
                        color = P4Panel.copy(alpha = 0.85f),
                        shape = RoundedCornerShape(4.dp),
                        modifier = Modifier.align(Alignment.BottomStart).padding(8.dp)
                    ) {
                        Text(statusNotice, fontSize = 10.sp, color = P4Muted, modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp))
                    }
                }
            }

            // Classic RA2 Right Tactical Sidebar (Radar + Cameo Icons)
            Surface(
                color = P4Panel,
                border = BorderStroke(1.dp, P4Border),
                shape = RoundedCornerShape(6.dp),
                modifier = Modifier.width(176.dp).fillMaxHeight()
            ) {
                Column(
                    modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(8.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                    horizontalAlignment = Alignment.CenterHorizontally
                ) {
                    // Radar Minimap
                    Box(
                        modifier = Modifier
                            .size(width = 156.dp, height = 104.dp)
                            .background(P4Bg, RoundedCornerShape(4.dp))
                            .pointerInput(selectedUnitIds, mapW, mapH) {
                                detectTapGestures { off ->
                                    if (selectedUnitIds.isEmpty()) return@detectTapGestures
                                    val cx = ((off.x / 156.dp.toPx()) * mapW).toInt().coerceIn(0, mapW - 1)
                                    val cy = ((off.y / 104.dp.toPx()) * mapH).toInt().coerceIn(0, mapH - 1)
                                    sendCmd(
                                        JSONObject().apply {
                                            put("cmd", "attack_move")
                                            put("unit_ids", JSONArray(selectedUnitIds.toList()))
                                            put("cell_x", cx)
                                            put("cell_y", cy)
                                        },
                                        "أمر رادار إلى ($cx,$cy)",
                                        sfx = "vtanmoa.wav"
                                    )
                                }
                            },
                        contentAlignment = Alignment.Center
                    ) {
                        val mb = minimapBitmap
                        if (mb != null) {
                            val mImg = remember(mb) { mb.asImageBitmap() }
                            Image(
                                bitmap = mImg,
                                contentDescription = "Radar",
                                filterQuality = FilterQuality.None,
                                contentScale = ContentScale.FillBounds,
                                modifier = Modifier.fillMaxSize()
                            )
                        }
                    }

                    Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        OutlinedButton(
                            onClick = { attackMoveMode = !attackMoveMode },
                            border = BorderStroke(1.dp, if (attackMoveMode) P4Red else P4Border),
                            shape = RoundedCornerShape(4.dp),
                            modifier = Modifier.weight(1f),
                            contentPadding = PaddingValues(vertical = 3.dp)
                        ) {
                            Text(if (attackMoveMode) "هجوم" else "تحرك", fontSize = 10.sp, color = if (attackMoveMode) P4Red else P4Text)
                        }
                        OutlinedButton(
                            onClick = { selectedUnitIds = emptySet() },
                            border = BorderStroke(1.dp, P4Border),
                            shape = RoundedCornerShape(4.dp),
                            modifier = Modifier.weight(1f),
                            contentPadding = PaddingValues(vertical = 3.dp)
                        ) {
                            Text("إلغاء", fontSize = 10.sp, color = P4Muted)
                        }
                    }

                    HorizontalDivider(color = P4Border)
                    Text("الوحدات (Cameo)", fontSize = 10.sp, fontWeight = FontWeight.Bold, color = P4Amber)

                    val infProd = snap?.optString("infantry_prod").orEmpty()
                    val vehProd = snap?.optString("vehicle_prod").orEmpty()
                    val infPct = snap?.optInt("infantry_pct") ?: 0
                    val vehPct = snap?.optInt("vehicle_pct") ?: 0

                    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        SIDEBAR_UNITS.forEach { slot ->
                            val progressPct = when {
                                infProd == slot.code -> infPct
                                vehProd == slot.code -> vehPct
                                else -> 0
                            }
                            CameoButton(
                                slot = slot,
                                iconBitmap = cameoCache[slot.code],
                                progressPct = progressPct
                            ) {
                                sendCmd(
                                    JSONObject().put("cmd", "train").put("code", slot.code),
                                    "جارٍ تدريب ${slot.label}",
                                    sfx = "uplace.wav"
                                )
                            }
                        }
                    }

                    HorizontalDivider(color = P4Border)
                    Text("المنشآت (Cameo)", fontSize = 10.sp, fontWeight = FontWeight.Bold, color = P4Amber)
                    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        SIDEBAR_BUILDINGS.forEach { slot ->
                            CameoButton(
                                slot = slot,
                                iconBitmap = cameoCache[slot.code],
                                progressPct = 0
                            ) {
                                sendCmd(
                                    JSONObject().put("cmd", "build").put("code", slot.code),
                                    "تم بناء ${slot.label}",
                                    sfx = "uplace.wav"
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun CameoButton(
    slot: CameoSlot,
    iconBitmap: Bitmap?,
    progressPct: Int,
    onClick: () -> Unit
) {
    Surface(
        onClick = onClick,
        color = P4Bg,
        border = BorderStroke(1.dp, if (progressPct > 0) P4Green else P4Border),
        shape = RoundedCornerShape(4.dp),
        modifier = Modifier.fillMaxWidth()
    ) {
        Column(modifier = Modifier.fillMaxWidth()) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = 6.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                Box(
                    modifier = Modifier.size(width = 48.dp, height = 36.dp).background(Color(0xFF1A222C), RoundedCornerShape(2.dp)),
                    contentAlignment = Alignment.Center
                ) {
                    if (iconBitmap != null) {
                        val img = remember(iconBitmap) { iconBitmap.asImageBitmap() }
                        Image(
                            bitmap = img,
                            contentDescription = slot.label,
                            filterQuality = FilterQuality.None,
                            contentScale = ContentScale.Crop,
                            modifier = Modifier.fillMaxSize()
                        )
                    } else {
                        Text(slot.code, fontFamily = FontFamily.Monospace, fontSize = 9.sp, fontWeight = FontWeight.Bold, color = P4Amber)
                    }
                }
                Column {
                    Text(slot.label, fontSize = 11.sp, fontWeight = FontWeight.SemiBold, color = P4Text)
                    Text(slot.code, fontFamily = FontFamily.Monospace, fontSize = 9.sp, color = P4Muted)
                }
            }
            if (progressPct > 0) {
                LinearProgressIndicator(
                    progress = { (progressPct / 100f).coerceIn(0f, 1f) },
                    modifier = Modifier.fillMaxWidth().height(3.dp),
                    color = P4Green,
                    trackColor = P4Border
                )
            }
        }
    }
}

@Composable
fun AudioPlayerScreen(assetDir: String) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    var entries by remember { mutableStateOf<List<AudioEntry>>(emptyList()) }
    var filterCat by remember { mutableStateOf("الكل") }
    var activeEntry by remember { mutableStateOf<AudioEntry?>(null) }
    var isDecoding by remember { mutableStateOf(false) }
    var isPlaying by remember { mutableStateOf(false) }
    var errorMsg by remember { mutableStateOf<String?>(null) }
    var player by remember { mutableStateOf<MediaPlayer?>(null) }

    LaunchedEffect(assetDir) {
        entries = withContext(Dispatchers.IO) {
            NativeBridge.loadAudioEntries(assetDir)
        }
    }

    DisposableEffect(Unit) {
        onDispose {
            player?.run { if (isPlaying) stop(); release() }
        }
    }

    val categories = listOf("الكل", "Music", "EVA", "Unit", "SFX", "UI")
    val filtered = remember(entries, filterCat) {
        if (filterCat == "الكل") entries else entries.filter { it.category == filterCat }
    }

    fun playEntry(entry: AudioEntry) {
        scope.launch {
            isDecoding = true
            errorMsg = null
            activeEntry = entry
            val wav = withContext(Dispatchers.IO) {
                NativeBridge.decodeAudioWav(assetDir, entry.source, entry.name)
            }
            if (wav == null || wav.size <= 44) {
                errorMsg = "تعذّر فك ترميز ${entry.name} (تأكد من وجوده في ملفاتك)"
                isPlaying = false
            } else {
                val mp = playDecodedWavBytes(context, "${entry.source}_${entry.name}", wav, player) {
                    isPlaying = false
                }
                player = mp
                isPlaying = mp != null
                if (mp == null) errorMsg = "تعذّر تشغيل الصوت عبر MediaPlayer"
            }
            isDecoding = false
        }
    }

    Column(modifier = Modifier.fillMaxSize().padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        // Now playing bar
        Surface(
            color = P4Panel,
            border = BorderStroke(1.dp, P4Border),
            shape = RoundedCornerShape(6.dp),
            modifier = Modifier.fillMaxWidth()
        ) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween
            ) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Icon(Icons.Rounded.MusicNote, contentDescription = null, tint = P4Amber)
                    Column {
                        Text(
                            text = activeEntry?.label ?: "مشغّل الموسيقى والأصوات (IMA ADPCM -> PCM16)",
                            fontWeight = FontWeight.Bold,
                            fontSize = 13.sp,
                            color = P4Text
                        )
                        Text(
                            text = activeEntry?.let { "${it.source}.mix / ${it.name}" }
                                ?: "يفك ضغط ملفات theme.mix و audio.mix محلياً عبر Rust دون إنترنت",
                            fontFamily = FontFamily.Monospace,
                            fontSize = 10.sp,
                            color = P4Muted
                        )
                    }
                }

                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (isDecoding) {
                        CircularProgressIndicator(modifier = Modifier.size(20.dp), color = P4Amber, strokeWidth = 2.dp)
                    }
                    IconButton(onClick = {
                        player?.let { mp ->
                            if (mp.isPlaying) {
                                mp.pause()
                                isPlaying = false
                            } else {
                                mp.start()
                                isPlaying = true
                            }
                        }
                    }) {
                        Icon(if (isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow, contentDescription = null, tint = P4Amber)
                    }
                    IconButton(onClick = {
                        player?.run {
                            if (isPlaying) stop()
                            release()
                        }
                        player = null
                        isPlaying = false
                    }) {
                        Icon(Icons.Rounded.Stop, contentDescription = null, tint = P4Red)
                    }
                }
            }
        }

        errorMsg?.let { Text(it, color = P4Red, fontSize = 12.sp) }

        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.horizontalScroll(rememberScrollState())) {
            categories.forEach { cat ->
                val active = cat == filterCat
                OutlinedButton(
                    onClick = { filterCat = cat },
                    border = BorderStroke(1.dp, if (active) P4Amber else P4Border),
                    shape = RoundedCornerShape(4.dp),
                    contentPadding = PaddingValues(horizontal = 10.dp, vertical = 4.dp)
                ) {
                    Text(cat, fontSize = 11.sp, color = if (active) P4Amber else P4Muted)
                }
            }
        }

        Surface(
            color = P4Panel,
            border = BorderStroke(1.dp, P4Border),
            shape = RoundedCornerShape(6.dp),
            modifier = Modifier.weight(1f).fillMaxWidth()
        ) {
            if (filtered.isEmpty()) {
                Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Text("لا توجد مقاطع صوتية مطابقة داخل theme.mix أو audio.mix", color = P4Muted, fontSize = 12.sp)
                }
            } else {
                LazyColumn(
                    modifier = Modifier.fillMaxSize().padding(8.dp),
                    verticalArrangement = Arrangement.spacedBy(5.dp)
                ) {
                    items(filtered) { item ->
                        val active = activeEntry?.name == item.name && activeEntry?.source == item.source
                        Surface(
                            onClick = { playEntry(item) },
                            color = if (active) P4Amber.copy(alpha = 0.14f) else P4Bg,
                            border = BorderStroke(1.dp, if (active) P4Amber else P4Border),
                            shape = RoundedCornerShape(5.dp)
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 9.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween
                            ) {
                                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                    Text(
                                        text = item.category,
                                        fontFamily = FontFamily.Monospace,
                                        fontSize = 10.sp,
                                        color = if (item.category == "Music") P4Green else P4Amber
                                    )
                                    Column {
                                        Text(item.label, fontSize = 12.sp, fontWeight = FontWeight.Medium, color = P4Text)
                                        Text("${item.source}.mix / ${item.name}", fontFamily = FontFamily.Monospace, fontSize = 10.sp, color = P4Muted)
                                    }
                                }
                                Text("${item.sizeBytes / 1024} KB", fontFamily = FontFamily.Monospace, fontSize = 10.sp, color = P4Muted)
                            }
                        }
                    }
                }
            }
        }
    }
}
