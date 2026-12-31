/**
 * @license
 * SPDX-License-Identifier: Apache-2.0
 */

import { CheckCircle2, FileArchive, FolderGit2, ShieldCheck, Smartphone, Wrench } from 'lucide-react';

const PROJECT_FILES = [
  { path: '.github/workflows/build-apk.yml', role: 'بناء libra2_reborn.so + اختبارات Rust + app-debug.apk عبر GitHub Actions' },
  { path: 'android-reborn/rust/src/mix.rs', role: 'قارئ MIX النظيف (Westwood Blowfish-ECB + SHA-1 + LMD + CRC32)' },
  { path: 'android-reborn/rust/src/lzo.rs', role: 'فك ضغط Format5 / LZO1X-1 لبيانات خرائط IsoMapPack5' },
  { path: 'android-reborn/rust/src/tmp.rs', role: 'قارئ وراسم البلاط الإيزومتري TMP (60x30) مع طبقات الارتفاع' },
  { path: 'android-reborn/rust/src/shp.rs', role: 'قارئ إطارات الشخصيات والمؤثرات SHP (Raw + RLE-Zero)' },
  { path: 'android-reborn/rust/src/vxl.rs', role: 'مفكك VXL/HVA وراسم إيزومتري Z-Buffer مع تلوين الفرق (16..31)' },
  { path: 'android-reborn/rust/src/sim.rs', role: 'محرك محاكاة حتمي (A*، اقتصاد، AI) + تحميل خرائط multi.mix + رادار' },
  { path: 'android-reborn/rust/src/audio.rs', role: 'مفكك Westwood IMA ADPCM (0x0011) إلى 16-bit PCM WAV للموسيقى والمؤثرات' },
  { path: 'android-reborn/rust/src/cameo.rs', role: 'قارئ أيقونات الشريط الجانبي 60x48 من cameo.mix بلوحة cameo.pal' },
  { path: 'android-reborn/app/src/main/java/com/reborn/ra2/Phase4Screens.kt', role: 'الشريط الجانبي الأصلي + الرادار + Cameos + مشغّل الصوت والموسيقى' },
  { path: 'android-reborn/app/src/main/java/com/reborn/ra2/MainActivity.kt', role: 'واجهة Android Landscape للوصول لكل العارضات واللعب دون إنترنت' },
];

const ROADMAP = [
  { phase: 'المرحلة 1', title: 'نواة قراءة MIX + تطبيق BYOF + GitHub Actions APK', done: true },
  { phase: 'المرحلة 2', title: 'فك LZO1X/PAL/TMP/SHP + عارض الخرائط باللمس وعارض SHP', done: true },
  { phase: 'المرحلة 3', title: 'مركبات VXL/HVA + محاكاة حتمية (A*، اقتصاد، أبراج، AI من rules.ini)', done: true },
  { phase: 'المرحلة 4 (الحالية)', title: 'الشريط الجانبي Cameo + رادار + خرائط حقيقية + صوت IMA ADPCM', done: true },
  { phase: 'المرحلة 5', title: 'لعب جماعي اختياري (Cloudflare Durable Objects + Supabase)', done: false },
];

export default function App() {
  return (
    <div className="min-h-screen bg-[#0B0F14] text-[#E6EDF3] selection:bg-[#D99B26]/30">
      <header className="border-b border-[#263241] bg-[#131A22]">
        <div className="mx-auto flex max-w-5xl items-center justify-between px-6 py-4">
          <div className="flex items-center gap-3">
            <span className="h-3 w-3 rounded-[2px] bg-[#C83E3B]" />
            <div>
              <h1 className="text-lg font-bold tracking-tight">Red Alert Reborn — المرحلة 4</h1>
              <p className="text-xs text-[#8B98A5]">مشروع Android Native (Kotlin) + Rust Core بنظام BYOF</p>
            </div>
          </div>
          <div className="flex items-center gap-2 text-xs text-[#8B98A5]">
            <ShieldCheck className="h-4 w-4 text-[#3FB950]" />
            <span>خالي من أصول EA · قراءة فقط · Offline</span>
          </div>
        </div>
      </header>

      <main className="mx-auto max-w-5xl space-y-8 px-6 py-8">
        <section className="grid gap-6 md:grid-cols-3">
          <div className="rounded-lg border border-[#263241] bg-[#131A22] p-5 md:col-span-2">
            <div className="mb-3 flex items-center gap-2 text-sm font-semibold text-[#D99B26]">
              <Smartphone className="h-4 w-4" />
              <span>جاهز للبناء عبر GitHub Actions (APK — المرحلة 4)</span>
            </div>
            <p className="text-sm leading-7 text-[#C9D1D9]">
              تضيف المرحلة 4 <strong className="font-semibold text-[#E6EDF3]">الشريط الجانبي الكلاسيكي</strong> مع أيقونات{' '}
              <span className="font-mono text-[#E6EDF3]" dir="ltr">cameo.mix</span> الأصلية ورادار تفاعلي وتحميل
              تضاريس ونقاط بداية خرائط{' '}
              <span className="font-mono text-[#E6EDF3]" dir="ltr">multi.mix</span> مباشرةً داخل المحاكاة، إلى جانب
              مفكك ومشغّل الصوتيات والموسيقى{' '}
              <span className="font-mono text-[#E6EDF3]" dir="ltr">IMA ADPCM (0x0011)</span> من{' '}
              <span className="font-mono text-[#E6EDF3]" dir="ltr">theme.mix</span> و
              <span className="font-mono text-[#E6EDF3]" dir="ltr">audio.mix</span> بالكامل دون إنترنت. عند دفع
              المستودع إلى GitHub يبني{' '}
              <span className="font-mono text-[#E6EDF3]" dir="ltr">build-apk.yml</span> حزمة{' '}
              <span className="font-mono text-[#E6EDF3]" dir="ltr">red-alert-reborn-phase4-arm64-debug-apk</span>.
            </p>
            <div className="mt-4 rounded border border-[#263241] bg-[#0B0F14] px-4 py-3 text-xs leading-6 text-[#8B98A5]">
              ملاحظة صريحة: بيئة المعاينة الحالية تعمل على الويب فقط ولا تحتوي على{' '}
              <span className="font-mono text-[#C9D1D9]" dir="ltr">cargo / NDK / Gradle</span>؛ لذلك لم يُبنَ ملف APK هنا
              بل يُبنى فعلياً على خوادم GitHub Actions.
            </div>
          </div>

          <div className="rounded-lg border border-[#263241] bg-[#131A22] p-5">
            <div className="mb-3 flex items-center gap-2 text-sm font-semibold text-[#D99B26]">
              <FileArchive className="h-4 w-4" />
              <span>أصول BYOF المُعتمدة</span>
            </div>
            <ul className="space-y-2 text-xs text-[#C9D1D9]">
              <li className="flex justify-between border-b border-[#263241]/70 pb-1.5">
                <span className="font-mono" dir="ltr">ra2.mix</span>
                <span className="text-[#3FB950]">rules + tmp + shp + vxl</span>
              </li>
              <li className="flex justify-between border-b border-[#263241]/70 pb-1.5">
                <span className="font-mono" dir="ltr">language.mix</span>
                <span className="text-[#3FB950]">audio + cameo + ra2.csf</span>
              </li>
              <li className="flex justify-between border-b border-[#263241]/70 pb-1.5">
                <span className="font-mono" dir="ltr">multi.mix</span>
                <span className="text-[#3FB950]">137 خريطة</span>
              </li>
              <li className="flex justify-between border-b border-[#263241]/70 pb-1.5">
                <span className="font-mono" dir="ltr">theme.mix</span>
                <span className="text-[#3FB950]">16 مقطعاً صوتياً</span>
              </li>
              <li className="flex justify-between">
                <span className="font-mono" dir="ltr">maps01/02 · movies01/02</span>
                <span className="text-[#D99B26]">للحملة فقط</span>
              </li>
            </ul>
          </div>
        </section>

        <section className="rounded-lg border border-[#263241] bg-[#131A22] p-5">
          <div className="mb-4 flex items-center gap-2 text-sm font-semibold text-[#E6EDF3]">
            <FolderGit2 className="h-4 w-4 text-[#D99B26]" />
            <span>هيكل الملفات المُنشأة في المشروع</span>
          </div>
          <div className="divide-y divide-[#263241]">
            {PROJECT_FILES.map((item) => (
              <div key={item.path} className="flex flex-col gap-1 py-2.5 sm:flex-row sm:items-center sm:justify-between">
                <span className="font-mono text-xs text-[#D99B26]" dir="ltr">
                  {item.path}
                </span>
                <span className="text-xs text-[#8B98A5]">{item.role}</span>
              </div>
            ))}
          </div>
        </section>

        <section className="rounded-lg border border-[#263241] bg-[#131A22] p-5">
          <div className="mb-4 flex items-center gap-2 text-sm font-semibold text-[#E6EDF3]">
            <Wrench className="h-4 w-4 text-[#D99B26]" />
            <span>خطة الوصول لدقة Red Alert 2 الأصلية</span>
          </div>
          <div className="grid gap-2.5 md:grid-cols-2">
            {ROADMAP.map((item) => (
              <div
                key={item.phase}
                className="flex items-start gap-3 rounded border border-[#263241] bg-[#0B0F14] px-3.5 py-3"
              >
                <CheckCircle2
                  className={`mt-0.5 h-4 w-4 shrink-0 ${item.done ? 'text-[#3FB950]' : 'text-[#445364]'}`}
                />
                <div>
                  <div className="text-xs font-semibold text-[#E6EDF3]">{item.phase}</div>
                  <div className="text-xs text-[#8B98A5]">{item.title}</div>
                </div>
              </div>
            ))}
          </div>
        </section>
      </main>
    </div>
  );
}
