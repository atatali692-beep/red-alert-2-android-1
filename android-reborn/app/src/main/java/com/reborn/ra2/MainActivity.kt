package com.reborn.ra2

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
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
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.FolderOpen
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.UploadFile
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.TabRowDefaults
import androidx.compose.material3.TabRowDefaults.tabIndicatorOffset
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private val BgCanvas = Color(0xFF0B0F14)
private val BgSurface = Color(0xFF131A22)
private val BorderLine = Color(0xFF263241)
private val TextPrimary = Color(0xFFE6EDF3)
private val TextMuted = Color(0xFF8B98A5)
private val AccentAmber = Color(0xFFD99B26)
private val AccentRed = Color(0xFFC83E3B)
private val AccentGreen = Color(0xFF3FB950)

private val TacticalColors = darkColorScheme(
    primary = AccentAmber,
    onPrimary = Color(0xFF0B0F14),
    background = BgCanvas,
    onBackground = TextPrimary,
    surface = BgSurface,
    onSurface = TextPrimary,
    error = AccentRed
)

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            MaterialTheme(colorScheme = TacticalColors) {
                CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Rtl) {
                    Surface(
                        modifier = Modifier.fillMaxSize(),
                        color = BgCanvas
                    ) {
                        RebornPhaseOneScreen()
                    }
                }
            }
        }
    }
}

@Composable
private fun RebornPhaseOneScreen() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    var report by remember { mutableStateOf<InspectionReport?>(null) }
    var isBusy by remember { mutableStateOf(false) }
    var progress by remember { mutableStateOf<ImportProgress?>(null) }
    var errorMessage by remember { mutableStateOf<String?>(null) }
    var selectedTab by remember { mutableIntStateOf(0) }
    var mapFilter by remember { mutableStateOf("") }

    suspend fun runInspection() {
        val dir = AssetImporter.getAssetsDir(context).absolutePath
        val result = withContext(Dispatchers.IO) {
            runCatching { parseInspectionReport(NativeBridge.inspectAssets(dir)) }
        }
        result.onSuccess { report = it }
            .onFailure { errorMessage = "فشل فحص الملفات عبر محرك Rust: ${it.message}" }
    }

    LaunchedEffect(Unit) {
        if (AssetImporter.hasImportedAssets(context)) {
            isBusy = true
            runInspection()
            isBusy = false
        }
    }

    val zipLauncher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            isBusy = true
            errorMessage = null
            val res = AssetImporter.importFromZip(context, uri) { p -> progress = p }
            progress = null
            res.onSuccess { runInspection() }
                .onFailure { errorMessage = it.message ?: "فشل استيراد ملف ZIP" }
            isBusy = false
        }
    }

    val folderLauncher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            isBusy = true
            errorMessage = null
            val res = AssetImporter.importFromFolder(context, uri) { p -> progress = p }
            progress = null
            res.onSuccess { runInspection() }
                .onFailure { errorMessage = it.message ?: "فشل استيراد المجلد" }
            isBusy = false
        }
    }

    Column(modifier = Modifier.fillMaxSize()) {
        // Compact landscape header
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(BgSurface)
                .padding(horizontal = 20.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(
                    modifier = Modifier
                        .size(10.dp)
                        .background(AccentRed, RoundedCornerShape(2.dp))
                )
                Spacer(modifier = Modifier.width(10.dp))
                Column {
                    Text(
                        text = "Red Alert Reborn — المرحلة 4",
                        fontSize = 16.sp,
                        fontWeight = FontWeight.Bold,
                        color = TextPrimary
                    )
                    Text(
                        text = "خرائط · SHP · VXL/HVA · الشريط الجانبي Cameo · محاكاة حتمية · صوت IMA ADPCM",
                        fontSize = 11.sp,
                        color = TextMuted
                    )
                }
            }

            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                OutlinedButton(
                    onClick = { zipLauncher.launch(arrayOf("application/zip", "application/x-zip-compressed", "*/*")) },
                    enabled = !isBusy,
                    border = BorderStroke(1.dp, BorderLine),
                    shape = RoundedCornerShape(6.dp)
                ) {
                    Icon(Icons.Rounded.UploadFile, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(modifier = Modifier.width(6.dp))
                    Text("ملف ZIP", fontSize = 12.sp)
                }
                OutlinedButton(
                    onClick = { folderLauncher.launch(null) },
                    enabled = !isBusy,
                    border = BorderStroke(1.dp, BorderLine),
                    shape = RoundedCornerShape(6.dp)
                ) {
                    Icon(Icons.Rounded.FolderOpen, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(modifier = Modifier.width(6.dp))
                    Text("مجلد اللعبة", fontSize = 12.sp)
                }
                if (report != null) {
                    IconButton(
                        onClick = {
                            AssetImporter.clearImportedAssets(context)
                            report = null
                            errorMessage = null
                        },
                        enabled = !isBusy
                    ) {
                        Icon(
                            Icons.Rounded.DeleteOutline,
                            contentDescription = "حذف النسخة المستوردة",
                            tint = TextMuted
                        )
                    }
                }
            }
        }
        HorizontalDivider(color = BorderLine)

        if (isBusy) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(BgSurface.copy(alpha = 0.7f))
                    .padding(horizontal = 20.dp, vertical = 10.dp)
            ) {
                LinearProgressIndicator(
                    modifier = Modifier.fillMaxWidth(),
                    color = AccentAmber,
                    trackColor = BorderLine
                )
                Spacer(modifier = Modifier.height(6.dp))
                val p = progress
                Text(
                    text = if (p != null) {
                        "جارٍ النسخ للقراءة فقط: ${p.currentFile} (${p.filesCopied} ملف · ${formatBytes(p.bytesCopied)})"
                    } else {
                        "جارٍ فك تشفير فهارس MIX وفحص الملفات عبر نواة Rust..."
                    },
                    fontSize = 12.sp,
                    color = TextMuted
                )
            }
            HorizontalDivider(color = BorderLine)
        }

        if (errorMessage != null) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(AccentRed.copy(alpha = 0.14f))
                    .padding(horizontal = 20.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                Icon(Icons.Rounded.WarningAmber, contentDescription = null, tint = AccentRed, modifier = Modifier.size(18.dp))
                Spacer(modifier = Modifier.width(8.dp))
                Text(text = errorMessage ?: "", color = TextPrimary, fontSize = 12.sp)
            }
        }

        val currentReport = report
        if (currentReport == null) {
            WelcomeByofState(
                enabled = !isBusy,
                onPickZip = { zipLauncher.launch(arrayOf("application/zip", "application/x-zip-compressed", "*/*")) },
                onPickFolder = { folderLauncher.launch(null) }
            )
        } else {
            InspectorDashboard(
                report = currentReport,
                selectedTab = selectedTab,
                onSelectTab = { selectedTab = it },
                mapFilter = mapFilter,
                onMapFilterChange = { mapFilter = it }
            )
        }
    }
}

@Composable
private fun WelcomeByofState(
    enabled: Boolean,
    onPickZip: () -> Unit,
    onPickFolder: () -> Unit
) {
    Row(
        modifier = Modifier
            .fillMaxSize()
            .padding(28.dp),
        horizontalArrangement = Arrangement.spacedBy(24.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Column(modifier = Modifier.weight(1.2f)) {
            Text(
                text = "استورد ملفات Red Alert 2 الأصلية محلياً",
                fontSize = 22.sp,
                fontWeight = FontWeight.Bold,
                color = TextPrimary
            )
            Spacer(modifier = Modifier.height(10.dp))
            Text(
                text = "لا يحتوي هذا التطبيق على أي ملفات مملوكة لـ EA ولا يطلب صلاحية الإنترنت. عند اختيار أرشيف ZIP أو مجلد اللعبة، يقرأ المحرك المكتوب بلغة Rust ملفات MIX المشفرة ويتحقق من القواعد والخرائط والصوتيات دون تعديل النسخة الأصلية أو تشغيل أي ملف EXE.",
                fontSize = 13.sp,
                lineHeight = 21.sp,
                color = TextMuted
            )
            Spacer(modifier = Modifier.height(20.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Button(
                    onClick = onPickZip,
                    enabled = enabled,
                    colors = ButtonDefaults.buttonColors(containerColor = AccentAmber, contentColor = BgCanvas),
                    shape = RoundedCornerShape(6.dp)
                ) {
                    Icon(Icons.Rounded.UploadFile, contentDescription = null, modifier = Modifier.size(18.dp))
                    Spacer(modifier = Modifier.width(8.dp))
                    Text("اختيار ملف ZIP", fontWeight = FontWeight.Bold)
                }
                OutlinedButton(
                    onClick = onPickFolder,
                    enabled = enabled,
                    border = BorderStroke(1.dp, BorderLine),
                    shape = RoundedCornerShape(6.dp)
                ) {
                    Icon(Icons.Rounded.FolderOpen, contentDescription = null, modifier = Modifier.size(18.dp))
                    Spacer(modifier = Modifier.width(8.dp))
                    Text("اختيار مجلد")
                }
            }
        }

        Surface(
            modifier = Modifier.weight(0.8f),
            color = BgSurface,
            shape = RoundedCornerShape(8.dp),
            border = BorderStroke(1.dp, BorderLine)
        ) {
            Column(modifier = Modifier.padding(18.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("الملفات المطلوبة (BYOF)", fontWeight = FontWeight.SemiBold, fontSize = 13.sp, color = AccentAmber)
                HorizontalDivider(color = BorderLine)
                FileHintRow("ra2.mix", "مطلوب — القواعد والوحدات والتضاريس")
                FileHintRow("language.mix", "مطلوب — النصوص والأصوات والأيقونات")
                FileHintRow("multi.mix", "مطلوب — خرائط اللعب الجماعي")
                FileHintRow("theme.mix", "اختياري — الموسيقى الأصلية")
                FileHintRow("maps01/02 & movies01/02", "اختياري — طور الحملة")
            }
        }
    }
}

@Composable
private fun FileHintRow(name: String, desc: String) {
    Column {
        Text(text = name, fontFamily = FontFamily.Monospace, fontSize = 12.sp, color = TextPrimary)
        Text(text = desc, fontSize = 11.sp, color = TextMuted)
    }
}

@Composable
private fun InspectorDashboard(
    report: InspectionReport,
    selectedTab: Int,
    onSelectTab: (Int) -> Unit,
    mapFilter: String,
    onMapFilterChange: (String) -> Unit
) {
    var activeMapName by remember { mutableStateOf<String?>(null) }

    val tabs = listOf(
        "ملفات MIX",
        "متداخلة",
        "القواعد",
        "الخرائط",
        "SHP",
        "VXL",
        "العب (Sidebar)",
        "الصوت والموسيقى"
    )

    Column(modifier = Modifier.fillMaxSize()) {
        if (activeMapName != null) {
            MapViewerScreen(
                assetDir = report.rootDir,
                mapName = activeMapName!!,
                onBackToList = { activeMapName = null }
            )
            return@Column
        }

        // Readiness strip
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(BgSurface.copy(alpha = 0.5f))
                .padding(horizontal = 20.dp, vertical = 10.dp),
            horizontalArrangement = Arrangement.spacedBy(24.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            StatusItem("جاهزية Skirmish / MP", report.skirmishReady)
            StatusItem("جاهزية الحملة الفردية", report.campaignReady)
            Text(
                text = "Taunts: ${report.tauntCount} WAV",
                fontFamily = FontFamily.Monospace,
                fontSize = 12.sp,
                color = TextMuted
            )
            report.csf?.let { csf ->
                Text(
                    text = "CSF: ${csf.labelCount} نص (${csf.languageName})",
                    fontSize = 12.sp,
                    color = TextMuted
                )
            }
        }

        TabRow(
            selectedTabIndex = selectedTab,
            containerColor = BgSurface,
            contentColor = AccentAmber,
            indicator = { tabPositions ->
                if (selectedTab < tabPositions.size) {
                    TabRowDefaults.SecondaryIndicator(
                        modifier = Modifier.tabIndicatorOffset(tabPositions[selectedTab]),
                        color = AccentAmber
                    )
                }
            },
            divider = { HorizontalDivider(color = BorderLine) }
        ) {
            tabs.forEachIndexed { index, title ->
                Tab(
                    selected = selectedTab == index,
                    onClick = { onSelectTab(index) },
                    text = {
                        Text(
                            text = title,
                            fontSize = 11.sp,
                            fontWeight = if (selectedTab == index) FontWeight.Bold else FontWeight.Normal,
                            color = if (selectedTab == index) AccentAmber else TextMuted
                        )
                    }
                )
            }
        }

        when (selectedTab) {
            0 -> MixFilesTab(report)
            1 -> NestedArchivesTab(report.nestedArchives)
            2 -> RulesTab(report.rules, report.art, report.warnings)
            3 -> MapsTab(report.mapNames, mapFilter, onMapFilterChange) { chosen -> activeMapName = chosen }
            4 -> SpriteViewerScreen(assetDir = report.rootDir)
            5 -> VoxelViewerScreen(assetDir = report.rootDir)
            6 -> ClassicPlayScreen(assetDir = report.rootDir, availableMaps = report.mapNames)
            7 -> AudioPlayerScreen(assetDir = report.rootDir)
        }
    }
}

@Composable
private fun StatusItem(label: String, ready: Boolean) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Icon(
            imageVector = if (ready) Icons.Rounded.CheckCircle else Icons.Rounded.WarningAmber,
            contentDescription = null,
            tint = if (ready) AccentGreen else AccentAmber,
            modifier = Modifier.size(16.dp)
        )
        Spacer(modifier = Modifier.width(6.dp))
        Text(
            text = "$label: ${if (ready) "مكتمل" else "غير مكتمل"}",
            fontSize = 12.sp,
            fontWeight = FontWeight.Medium,
            color = if (ready) TextPrimary else AccentAmber
        )
    }
}

@Composable
private fun MixFilesTab(report: InspectionReport) {
    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp)
    ) {
        items(report.mixFiles) { item ->
            val statusColor = when (item.status) {
                "ok" -> AccentGreen
                "empty", "missing" -> AccentAmber
                else -> AccentRed
            }
            val statusText = when (item.status) {
                "ok" -> "سليم ومقروء"
                "empty" -> "فارغ (0 B)"
                "missing" -> "غير موجود"
                else -> "خطأ"
            }
            Surface(
                color = BgSurface,
                shape = RoundedCornerShape(6.dp),
                border = BorderStroke(1.dp, BorderLine)
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Column {
                        Text(item.filename, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.SemiBold, fontSize = 13.sp, color = TextPrimary)
                        val detail = if (item.status == "ok") {
                            "${item.entryCount} ملف داخلي · ${if (item.encrypted) "مشفّر Blowfish" else "غير مشفّر"}${if (item.hasChecksum) " + SHA-1" else ""}"
                        } else {
                            item.error ?: "غير متوفر في المجلد المستورد"
                        }
                        Text(detail, fontSize = 11.sp, color = TextMuted)
                    }
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                        Text(formatBytes(item.sizeBytes), fontFamily = FontFamily.Monospace, fontSize = 12.sp, color = TextMuted)
                        Text(statusText, fontSize = 12.sp, fontWeight = FontWeight.Bold, color = statusColor)
                    }
                }
            }
        }
    }
}

@Composable
private fun NestedArchivesTab(itemsList: List<NestedMixStatus>) {
    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp)
    ) {
        items(itemsList) { sub ->
            Surface(
                color = BgSurface,
                shape = RoundedCornerShape(6.dp),
                border = BorderStroke(1.dp, BorderLine)
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp, vertical = 10.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text(
                        text = "${sub.parent} / ${sub.name}",
                        fontFamily = FontFamily.Monospace,
                        fontSize = 12.sp,
                        color = TextPrimary
                    )
                    Text(
                        text = buildString {
                            append(formatBytes(sub.sizeBytes))
                            sub.entryCount?.let { append(" · $it ملف") }
                            sub.encrypted?.let { append(if (it) " · Blowfish" else " · Plain") }
                        },
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp,
                        color = TextMuted
                    )
                }
            }
        }
    }
}

@Composable
private fun RulesTab(rules: RulesSummary?, art: ArtSummary?, warnings: List<String>) {
    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp)
    ) {
        if (rules == null) {
            item {
                Text("لم يُعثر على rules.ini داخل local.mix.", color = AccentAmber, fontSize = 13.sp)
            }
            return@LazyColumn
        }
        item {
            Surface(
                color = BgSurface,
                shape = RoundedCornerShape(6.dp),
                border = BorderStroke(1.dp, BorderLine)
            ) {
                Column(modifier = Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("rules.ini — ${rules.rulesName ?: "Official Rules"}", fontWeight = FontWeight.Bold, fontSize = 14.sp, color = AccentAmber)
                    Text(
                        text = "الحجم: ${formatBytes(rules.sizeBytes.toLong())} · الأقسام: ${rules.totalSections}" +
                            (art?.let { " | art.ini: ${formatBytes(it.sizeBytes.toLong())} (${it.totalSections} قسم)" } ?: ""),
                        fontSize = 12.sp,
                        color = TextMuted
                    )
                    HorizontalDivider(color = BorderLine)
                    Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                        StatCell("المشاة", rules.infantryCount.toString())
                        StatCell("المركبات", rules.vehicleCount.toString())
                        StatCell("الطائرات", rules.aircraftCount.toString())
                        StatCell("المباني", rules.buildingCount.toString())
                        StatCell("الأسلحة الخارقة", rules.superweaponCount.toString())
                        StatCell("Warheads", rules.warheadCount.toString())
                    }
                    HorizontalDivider(color = BorderLine)
                    Text("الدول (${rules.countries.size}): ${rules.countries.joinToString(", ")}", fontSize = 11.sp, color = TextPrimary)
                }
            }
        }
        if (warnings.isNotEmpty()) {
            item {
                Surface(
                    color = AccentAmber.copy(alpha = 0.08f),
                    shape = RoundedCornerShape(6.dp),
                    border = BorderStroke(1.dp, AccentAmber.copy(alpha = 0.4f))
                ) {
                    Column(modifier = Modifier.fillMaxWidth().padding(14.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text("ملاحظات الفحص", fontWeight = FontWeight.SemiBold, fontSize = 12.sp, color = AccentAmber)
                        warnings.forEach { w ->
                            Text("• $w", fontSize = 11.sp, color = TextPrimary)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun StatCell(label: String, value: String) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Text(value, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold, fontSize = 18.sp, color = TextPrimary)
        Text(label, fontSize = 11.sp, color = TextMuted)
    }
}

@Composable
private fun MapsTab(
    maps: List<String>,
    filter: String,
    onFilterChange: (String) -> Unit,
    onOpenMap: (String) -> Unit
) {
    val filtered = remember(maps, filter) {
        if (filter.isBlank()) maps else maps.filter { it.contains(filter, ignoreCase = true) }
    }
    Column(modifier = Modifier.fillMaxSize().padding(16.dp)) {
        OutlinedTextField(
            value = filter,
            onValueChange = onFilterChange,
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            leadingIcon = { Icon(Icons.Rounded.Search, contentDescription = null, tint = TextMuted) },
            placeholder = { Text("ابحث باسم الخريطة مثل mp03t4 أو bayopigs — اضغط للعرض", fontSize = 12.sp) },
            colors = OutlinedTextFieldDefaults.colors(
                focusedBorderColor = AccentAmber,
                unfocusedBorderColor = BorderLine,
                focusedContainerColor = BgSurface,
                unfocusedContainerColor = BgSurface
            )
        )
        Spacer(modifier = Modifier.height(10.dp))
        LazyColumn(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            items(filtered) { name ->
                Surface(
                    onClick = { onOpenMap(name) },
                    color = BgSurface,
                    shape = RoundedCornerShape(6.dp),
                    border = BorderStroke(1.dp, BorderLine)
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 14.dp, vertical = 10.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Text(
                            text = name,
                            fontFamily = FontFamily.Monospace,
                            fontSize = 12.sp,
                            color = TextPrimary
                        )
                        Text(
                            text = "فتح بالعارض ←",
                            fontSize = 11.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = AccentAmber
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun ThemesTab(tracks: List<String>) {
    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp)
    ) {
        items(tracks) { track ->
            Surface(
                color = BgSurface,
                shape = RoundedCornerShape(6.dp),
                border = BorderStroke(1.dp, BorderLine)
            ) {
                Text(
                    text = track,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 12.sp,
                    color = TextPrimary,
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 14.dp, vertical = 10.dp)
                )
            }
        }
    }
}

private fun formatBytes(bytes: Long): String {
    if (bytes <= 0L) return "0 B"
    val mb = bytes / 1_048_576.0
    if (mb >= 1.0) return String.format("%.2f MB", mb)
    val kb = bytes / 1024.0
    return String.format("%.1f KB", kb)
}
