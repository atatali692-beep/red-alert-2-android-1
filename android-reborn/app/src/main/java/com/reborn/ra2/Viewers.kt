package com.reborn.ra2

import android.graphics.Bitmap
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTransformGestures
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.ZoomIn
import androidx.compose.material.icons.rounded.ZoomOut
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
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

private val ViewerBg = Color(0xFF080C12)
private val ViewerPanel = Color(0xFF131A22)
private val ViewerBorder = Color(0xFF263241)
private val ViewerText = Color(0xFFE6EDF3)
private val ViewerMuted = Color(0xFF8B98A5)
private val ViewerAmber = Color(0xFFD99B26)

@Composable
fun MapViewerScreen(
    assetDir: String,
    mapName: String,
    onBackToList: () -> Unit
) {
    val scope = rememberCoroutineScope()
    var isLoading by remember(mapName) { mutableStateOf(true) }
    var errorText by remember(mapName) { mutableStateOf<String?>(null) }
    var bitmap by remember(mapName) { mutableStateOf<Bitmap?>(null) }
    var meta by remember(mapName) { mutableStateOf<JSONObject?>(null) }

    var scale by remember(mapName) { mutableFloatStateOf(1f) }
    var offsetX by remember(mapName) { mutableFloatStateOf(0f) }
    var offsetY by remember(mapName) { mutableFloatStateOf(0f) }

    fun loadMap() {
        scope.launch {
            isLoading = true
            errorText = null
            val res = withContext(Dispatchers.IO) {
                NativeBridge.renderMap(assetDir, mapName, maxWidth = 2048)
            }
            bitmap = res.bitmap
            errorText = res.error
            meta = runCatching {
                if (res.metadataJson.isNotBlank()) JSONObject(res.metadataJson) else null
            }.getOrNull()
            scale = 1f
            offsetX = 0f
            offsetY = 0f
            isLoading = false
        }
    }

    LaunchedEffect(assetDir, mapName) {
        loadMap()
    }

    Column(modifier = Modifier.fillMaxSize()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(ViewerPanel)
                .padding(horizontal = 16.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedButton(
                    onClick = onBackToList,
                    border = BorderStroke(1.dp, ViewerBorder),
                    shape = RoundedCornerShape(6.dp)
                ) {
                    Text("قائمة الخرائط", fontSize = 11.sp)
                }
                Column {
                    Text(
                        text = mapName,
                        fontFamily = FontFamily.Monospace,
                        fontWeight = FontWeight.Bold,
                        fontSize = 13.sp,
                        color = ViewerAmber
                    )
                    meta?.let { m ->
                        Text(
                            text = "${m.optString("theater")} · ${m.optInt("cell_count")} خلية · ${m.optInt("structure_count")} مبنى · ${m.optInt("terrain_count")} شجرة · ${m.optInt("waypoint_count")} نقطة بداية",
                            fontSize = 10.sp,
                            color = ViewerMuted
                        )
                    }
                }
            }

            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                IconButton(onClick = { scale = (scale / 1.3f).coerceIn(0.6f, 6f) }) {
                    Icon(Icons.Rounded.ZoomOut, contentDescription = "تصغير", tint = ViewerText)
                }
                Text("${(scale * 100).toInt()}%", fontFamily = FontFamily.Monospace, fontSize = 11.sp, color = ViewerMuted)
                IconButton(onClick = { scale = (scale * 1.3f).coerceIn(0.6f, 6f) }) {
                    Icon(Icons.Rounded.ZoomIn, contentDescription = "تكبير", tint = ViewerText)
                }
                IconButton(onClick = {
                    scale = 1f
                    offsetX = 0f
                    offsetY = 0f
                }) {
                    Icon(Icons.Rounded.Refresh, contentDescription = "إعادة الضبط", tint = ViewerAmber)
                }
            }
        }
        HorizontalDivider(color = ViewerBorder)

        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(ViewerBg)
                .clipToBounds()
                .pointerInput(mapName) {
                    detectTransformGestures { _, pan, zoom, _ ->
                        scale = (scale * zoom).coerceIn(0.6f, 6f)
                        offsetX += pan.x
                        offsetY += pan.y
                    }
                },
            contentAlignment = Alignment.Center
        ) {
            when {
                isLoading -> Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    CircularProgressIndicator(color = ViewerAmber)
                    Spacer(modifier = Modifier.height(10.dp))
                    Text(
                        text = "جارٍ فك LZO1X ورسم بلاطات TMP الأصلية للخريطة...",
                        fontSize = 12.sp,
                        color = ViewerMuted
                    )
                }

                errorText != null -> Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.padding(24.dp)) {
                    Text(errorText ?: "", color = Color(0xFFC83E3B), fontSize = 13.sp)
                    Spacer(modifier = Modifier.height(12.dp))
                    Button(
                        onClick = { loadMap() },
                        colors = ButtonDefaults.buttonColors(containerColor = ViewerAmber, contentColor = ViewerBg)
                    ) {
                        Text("إعادة المحاولة")
                    }
                }

                bitmap != null -> {
                    val img = remember(bitmap) { bitmap!!.asImageBitmap() }
                    Image(
                        bitmap = img,
                        contentDescription = mapName,
                        contentScale = ContentScale.Fit,
                        filterQuality = FilterQuality.Low,
                        modifier = Modifier
                            .fillMaxSize()
                            .graphicsLayer(
                                scaleX = scale,
                                scaleY = scale,
                                translationX = offsetX,
                                translationY = offsetY
                            )
                    )
                }
            }

            if (bitmap != null && !isLoading) {
                Surface(
                    color = ViewerPanel.copy(alpha = 0.85f),
                    border = BorderStroke(1.dp, ViewerBorder),
                    shape = RoundedCornerShape(6.dp),
                    modifier = Modifier
                        .align(Alignment.BottomStart)
                        .padding(12.dp)
                ) {
                    val loaded = meta?.optInt("tiles_loaded") ?: 0
                    val missing = meta?.optInt("tiles_missing") ?: 0
                    Text(
                        text = "اسحب للتحريك · قرص للتكبير | بلاطات TMP محمّلة: $loaded" +
                            if (missing > 0) " · احتياط: $missing" else "",
                        fontSize = 10.sp,
                        color = ViewerMuted,
                        modifier = Modifier.padding(horizontal = 10.dp, vertical = 6.dp)
                    )
                }
            }
        }
    }
}

private val KNOWN_SPRITES = listOf(
    "gi.shp" to "Allied GI",
    "tany.shp" to "Tanya",
    "engineer.shp" to "Engineer",
    "adog.shp" to "Allied Attack Dog",
    "dog.shp" to "Soviet Attack Dog",
    "seal.shp" to "Navy SEAL",
    "spy.shp" to "Spy",
    "cleg.shp" to "Chrono Legionnaire",
    "shk.shp" to "Tesla Trooper",
    "deso.shp" to "Desolator",
    "flakt.shp" to "Flak Trooper",
    "ivan.shp" to "Crazy Ivan",
    "yuri.shp" to "Yuri",
    "dlph.shp" to "Dolphin",
    "sqd.shp" to "Giant Squid",
    "parach.shp" to "Parachute",
    "nukeball.shp" to "Nuke Ball"
)

@Composable
fun SpriteViewerScreen(assetDir: String) {
    var selectedShp by remember { mutableStateOf("gi.shp") }
    var selectedPal by remember { mutableStateOf("unittem.pal") }
    var frameIndex by remember { mutableIntStateOf(0) }
    var frameCount by remember { mutableIntStateOf(1) }
    var bitmap by remember { mutableStateOf<Bitmap?>(null) }
    var isLoading by remember { mutableStateOf(false) }

    LaunchedEffect(assetDir, selectedShp, selectedPal, frameIndex) {
        isLoading = true
        val res = withContext(Dispatchers.IO) {
            NativeBridge.decodeSprite(assetDir, selectedShp, selectedPal, frameIndex)
        }
        if (res != null) {
            bitmap = res.bitmap
            frameCount = res.frameCount.coerceAtLeast(1)
        } else {
            bitmap = null
        }
        isLoading = false
    }

    Row(modifier = Modifier.fillMaxSize().padding(14.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        Surface(
            color = ViewerPanel,
            border = BorderStroke(1.dp, ViewerBorder),
            shape = RoundedCornerShape(6.dp),
            modifier = Modifier.width(230.dp).fillMaxHeight()
        ) {
            LazyColumn(modifier = Modifier.padding(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                items(KNOWN_SPRITES) { (file, label) ->
                    val active = file == selectedShp
                    Surface(
                        onClick = {
                            selectedShp = file
                            frameIndex = 0
                        },
                        color = if (active) ViewerAmber.copy(alpha = 0.16f) else Color.Transparent,
                        border = if (active) BorderStroke(1.dp, ViewerAmber) else null,
                        shape = RoundedCornerShape(4.dp)
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(horizontal = 10.dp, vertical = 8.dp),
                            horizontalArrangement = Arrangement.SpaceBetween
                        ) {
                            Text(label, fontSize = 12.sp, color = if (active) ViewerAmber else ViewerText)
                            Text(file, fontFamily = FontFamily.Monospace, fontSize = 10.sp, color = ViewerMuted)
                        }
                    }
                }
            }
        }

        Column(modifier = Modifier.weight(1f).fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text("لوحة الألوان:", fontSize = 12.sp, color = ViewerMuted)
                listOf("unittem.pal", "unitsno.pal", "uniturb.pal").forEach { pal ->
                    val active = pal == selectedPal
                    OutlinedButton(
                        onClick = { selectedPal = pal },
                        border = BorderStroke(1.dp, if (active) ViewerAmber else ViewerBorder),
                        shape = RoundedCornerShape(5.dp)
                    ) {
                        Text(pal, fontFamily = FontFamily.Monospace, fontSize = 11.sp, color = if (active) ViewerAmber else ViewerText)
                    }
                }
            }

            Surface(
                color = ViewerBg,
                border = BorderStroke(1.dp, ViewerBorder),
                shape = RoundedCornerShape(6.dp),
                modifier = Modifier.weight(1f).fillMaxWidth()
            ) {
                Box(contentAlignment = Alignment.Center, modifier = Modifier.fillMaxSize()) {
                    if (isLoading && bitmap == null) {
                        CircularProgressIndicator(color = ViewerAmber)
                    } else if (bitmap != null) {
                        val img = remember(bitmap) { bitmap!!.asImageBitmap() }
                        Image(
                            bitmap = img,
                            contentDescription = selectedShp,
                            filterQuality = FilterQuality.None,
                            contentScale = ContentScale.Fit,
                            modifier = Modifier.size(220.dp)
                        )
                    } else {
                        Text("تعذّر فك ملف $selectedShp من conquer.mix", color = ViewerMuted, fontSize = 12.sp)
                    }
                }
            }

            Surface(
                color = ViewerPanel,
                border = BorderStroke(1.dp, ViewerBorder),
                shape = RoundedCornerShape(6.dp)
            ) {
                Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 8.dp)) {
                    Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                        Text(selectedShp, fontFamily = FontFamily.Monospace, fontSize = 12.sp, color = ViewerAmber)
                        Text("الإطار ${frameIndex + 1} / $frameCount", fontFamily = FontFamily.Monospace, fontSize = 12.sp, color = ViewerText)
                    }
                    Slider(
                        value = frameIndex.toFloat().coerceIn(0f, (frameCount - 1).coerceAtLeast(1).toFloat()),
                        onValueChange = { frameIndex = it.toInt() },
                        valueRange = 0f..(frameCount - 1).coerceAtLeast(1).toFloat(),
                        enabled = frameCount > 1,
                        colors = SliderDefaults.colors(
                            thumbColor = ViewerAmber,
                            activeTrackColor = ViewerAmber,
                            inactiveTrackColor = ViewerBorder
                        )
                    )
                }
            }
        }
    }
}
