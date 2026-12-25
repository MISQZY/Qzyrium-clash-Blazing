package com.qzyrium.vpn.ui.theme

import androidx.compose.runtime.Immutable
import com.qzyrium.vpn.data.CustomThemePack
import java.util.Calendar
import java.util.Locale

@Immutable
data class MonthDay(
    val month: Int,
    val day: Int,
) {
    fun isValid(): Boolean {
        val maxDay = when (month) {
            1, 3, 5, 7, 8, 10, 12 -> 31
            4, 6, 9, 11 -> 30
            2 -> 29
            else -> 0
        }
        return day in 1..maxDay
    }

    private fun ordinalKey(): Int = month * 100 + day

    fun isInRange(start: MonthDay, end: MonthDay): Boolean {
        if (!isValid() || !start.isValid() || !end.isValid()) return false
        val cur = ordinalKey()
        val s = start.ordinalKey()
        val e = end.ordinalKey()
        return if (s <= e) {
            cur in s..e
        } else {
            cur >= s || cur <= e
        }
    }

    companion object {
        fun today(): MonthDay {
            val cal = Calendar.getInstance()
            return MonthDay(
                month = cal.get(Calendar.MONTH) + 1,
                day = cal.get(Calendar.DAY_OF_MONTH),
            )
        }
    }
}

enum class SeasonalEffect(val wireValue: String) {
    SNOW("snow"),
    HEARTS("hearts"),
    SAKURA("sakura"),
    FIREFLIES("fireflies"),
    LEAVES("leaves"),
    SPOOKY("spooky");

    companion object {
        fun fromWire(raw: String?): SeasonalEffect? = when (raw?.trim()?.lowercase(Locale.US)) {
            "snow" -> SNOW
            "hearts" -> HEARTS
            "sakura" -> SAKURA
            "fireflies" -> FIREFLIES
            "leaves" -> LEAVES
            "spooky" -> SPOOKY
            else -> null
        }
    }
}

@Immutable
data class SeasonalThemeSpec(
    val id: String,
    val nameEn: String,
    val nameRu: String,
    val greetingTitleEn: String,
    val greetingTitleRu: String,
    val greetingBodyEn: String,
    val greetingBodyRu: String,
    val start: MonthDay,
    val end: MonthDay,
    val effect: SeasonalEffect?,
    val pack: CustomThemePack,
) {
    fun isActiveOn(date: MonthDay): Boolean = date.isInRange(start, end)

    fun localizedName(isRussian: Boolean): String = if (isRussian) nameRu else nameEn

    fun localizedGreeting(isRussian: Boolean): Pair<String, String> =
        if (isRussian) greetingTitleRu to greetingBodyRu else greetingTitleEn to greetingBodyEn

    fun seasonDismissKey(year: Int, month: Int): String {
        val seasonYear = if (start.month > end.month && month <= end.month) year - 1 else year
        return "$id-$seasonYear"
    }

    fun currentDismissKey(): String {
        val cal = Calendar.getInstance()
        return seasonDismissKey(cal.get(Calendar.YEAR), cal.get(Calendar.MONTH) + 1)
    }

    fun dateRangeLabel(isRussian: Boolean): String = if (isRussian) {
        String.format(Locale.US, "%02d.%02d–%02d.%02d", start.day, start.month, end.day, end.month)
    } else {
        "${monthShortEn(start.month)} ${start.day} – ${monthShortEn(end.month)} ${end.day}"
    }
}

private fun monthShortEn(month: Int): String = when (month) {
    1 -> "Jan"
    2 -> "Feb"
    3 -> "Mar"
    4 -> "Apr"
    5 -> "May"
    6 -> "Jun"
    7 -> "Jul"
    8 -> "Aug"
    9 -> "Sep"
    10 -> "Oct"
    11 -> "Nov"
    12 -> "Dec"
    else -> "?"
}

const val NEW_YEAR_THEME_ID: String = "seasonal-new-year"
const val VALENTINES_THEME_ID: String = "seasonal-valentines"
const val SPRING_BLOSSOM_THEME_ID: String = "seasonal-spring-blossom"
const val SUMMER_SOLSTICE_THEME_ID: String = "seasonal-summer-solstice"
const val AUTUMN_THEME_ID: String = "seasonal-autumn"
const val HALLOWEEN_THEME_ID: String = "seasonal-halloween"

val NEW_YEAR_SEASONAL_THEME: SeasonalThemeSpec = SeasonalThemeSpec(
    id = NEW_YEAR_THEME_ID,
    nameEn = "New Year",
    nameRu = "Новогодняя",
    greetingTitleEn = "Happy New Year!",
    greetingTitleRu = "С Новым годом!",
    greetingBodyEn = "Wishing you fast and steady connections all year.",
    greetingBodyRu = "Пусть год будет быстрым и стабильным!",
    start = MonthDay(month = 12, day = 1),
    end = MonthDay(month = 1, day = 31),
    effect = SeasonalEffect.SNOW,
    pack = CustomThemePack(
        id = NEW_YEAR_THEME_ID,
        name = "New Year",
        mode = "dark",
        colors = mapOf(
            "--background" to "#0a111d",
            "--foreground" to "#eef5ff",
            "--card" to "#111b2b",
            "--popover" to "#152236",
            "--primary" to "#56ccf2",
            "--primary-foreground" to "#061522",
            "--secondary" to "#1a2940",
            "--muted" to "#152235",
            "--muted-foreground" to "#93acc8",
            "--accent" to "#17344d",
            "--accent-foreground" to "#bae6fd",
            "--border" to "#243650",
            "--input" to "#293e5c",
            "--sidebar" to "#080e18",
            "--sidebar-accent" to "#132033",
            "--success" to "#34d399",
            "--warning" to "#fbbf24",
            "--destructive" to "#f87171",
            "--info" to "#7dd3fc",
            "--radius" to "10px",
        ),
        builtIn = true,
    ),
)

val VALENTINES_SEASONAL_THEME: SeasonalThemeSpec = SeasonalThemeSpec(
    id = VALENTINES_THEME_ID,
    nameEn = "Valentine's Day",
    nameRu = "День всех влюблённых",
    greetingTitleEn = "Happy Valentine's Day!",
    greetingTitleRu = "С Днём влюблённых!",
    greetingBodyEn = "Stay close to the ones who matter.",
    greetingBodyRu = "Тёплого дня и близких всегда на связи!",
    start = MonthDay(month = 2, day = 12),
    end = MonthDay(month = 2, day = 16),
    effect = SeasonalEffect.HEARTS,
    pack = CustomThemePack(
        id = VALENTINES_THEME_ID,
        name = "Valentine's Day",
        mode = "dark",
        colors = mapOf(
            "--background" to "#140b12",
            "--foreground" to "#fdf2f8",
            "--card" to "#1f111c",
            "--popover" to "#261522",
            "--primary" to "#f472b6",
            "--primary-foreground" to "#1f0714",
            "--secondary" to "#2d1828",
            "--muted" to "#251421",
            "--muted-foreground" to "#c79eb8",
            "--accent" to "#3b1a30",
            "--accent-foreground" to "#fbcfe8",
            "--border" to "#44223a",
            "--input" to "#4d2742",
            "--sidebar" to "#0f080e",
            "--sidebar-accent" to "#23131f",
            "--success" to "#34d399",
            "--warning" to "#fbbf24",
            "--destructive" to "#fb7185",
            "--info" to "#e879f9",
            "--radius" to "10px",
        ),
        builtIn = true,
    ),
)

val SPRING_BLOSSOM_SEASONAL_THEME: SeasonalThemeSpec = SeasonalThemeSpec(
    id = SPRING_BLOSSOM_THEME_ID,
    nameEn = "Spring Blossom",
    nameRu = "Весеннее цветение",
    greetingTitleEn = "Happy Spring!",
    greetingTitleRu = "С весной!",
    greetingBodyEn = "Fresh breeze and bright days ahead.",
    greetingBodyRu = "Лёгкого бриза и яркого настроения!",
    start = MonthDay(month = 3, day = 20),
    end = MonthDay(month = 4, day = 5),
    effect = SeasonalEffect.SAKURA,
    pack = CustomThemePack(
        id = SPRING_BLOSSOM_THEME_ID,
        name = "Spring Blossom",
        mode = "dark",
        colors = mapOf(
            "--background" to "#0f0d18",
            "--foreground" to "#f5f0ff",
            "--card" to "#181426",
            "--popover" to "#1f1a31",
            "--primary" to "#f9a8d4",
            "--primary-foreground" to "#1c0b16",
            "--secondary" to "#251f38",
            "--muted" to "#1e192e",
            "--muted-foreground" to "#b4a7cc",
            "--accent" to "#32223d",
            "--accent-foreground" to "#fce7f3",
            "--border" to "#362c4f",
            "--input" to "#3f335c",
            "--sidebar" to "#0b0912",
            "--sidebar-accent" to "#1b162a",
            "--success" to "#34d399",
            "--warning" to "#fcd34d",
            "--destructive" to "#fb7185",
            "--info" to "#c4b5fd",
            "--radius" to "10px",
        ),
        builtIn = true,
    ),
)

val SUMMER_SOLSTICE_SEASONAL_THEME: SeasonalThemeSpec = SeasonalThemeSpec(
    id = SUMMER_SOLSTICE_THEME_ID,
    nameEn = "Summer Solstice",
    nameRu = "Летнее солнцестояние",
    greetingTitleEn = "Happy Summer!",
    greetingTitleRu = "С приходом лета!",
    greetingBodyEn = "Warm nights and open horizons.",
    greetingBodyRu = "Тёплых вечеров и свободного интернета!",
    start = MonthDay(month = 6, day = 20),
    end = MonthDay(month = 6, day = 30),
    effect = SeasonalEffect.FIREFLIES,
    pack = CustomThemePack(
        id = SUMMER_SOLSTICE_THEME_ID,
        name = "Summer Solstice",
        mode = "dark",
        colors = mapOf(
            "--background" to "#091311",
            "--foreground" to "#ecfdf5",
            "--card" to "#10201d",
            "--popover" to "#152a26",
            "--primary" to "#2dd4bf",
            "--primary-foreground" to "#041a17",
            "--secondary" to "#18312c",
            "--muted" to "#132622",
            "--muted-foreground" to "#8eb8ae",
            "--accent" to "#173832",
            "--accent-foreground" to "#99f6e4",
            "--border" to "#22423b",
            "--input" to "#284d45",
            "--sidebar" to "#070e0d",
            "--sidebar-accent" to "#122320",
            "--success" to "#4ade80",
            "--warning" to "#fbbf24",
            "--destructive" to "#f87171",
            "--info" to "#38bdf8",
            "--radius" to "10px",
        ),
        builtIn = true,
    ),
)

val AUTUMN_SEASONAL_THEME: SeasonalThemeSpec = SeasonalThemeSpec(
    id = AUTUMN_THEME_ID,
    nameEn = "Golden Autumn",
    nameRu = "Золотая осень",
    greetingTitleEn = "Cozy Autumn!",
    greetingTitleRu = "Уютной осени!",
    greetingBodyEn = "Warm evenings and smooth tunnels.",
    greetingBodyRu = "Тёплых вечеров и надёжной сети!",
    start = MonthDay(month = 9, day = 22),
    end = MonthDay(month = 10, day = 10),
    effect = SeasonalEffect.LEAVES,
    pack = CustomThemePack(
        id = AUTUMN_THEME_ID,
        name = "Golden Autumn",
        mode = "dark",
        colors = mapOf(
            "--background" to "#140f0c",
            "--foreground" to "#fef3e8",
            "--card" to "#1f1712",
            "--popover" to "#281e18",
            "--primary" to "#f59e0b",
            "--primary-foreground" to "#1c0e02",
            "--secondary" to "#2e221b",
            "--muted" to "#251c16",
            "--muted-foreground" to "#bfa690",
            "--accent" to "#3b2718",
            "--accent-foreground" to "#fde68a",
            "--border" to "#443225",
            "--input" to "#503b2c",
            "--sidebar" to "#0f0b09",
            "--sidebar-accent" to "#231a14",
            "--success" to "#4ade80",
            "--warning" to "#fbbf24",
            "--destructive" to "#ef4444",
            "--info" to "#fb923c",
            "--radius" to "10px",
        ),
        builtIn = true,
    ),
)

val HALLOWEEN_SEASONAL_THEME: SeasonalThemeSpec = SeasonalThemeSpec(
    id = HALLOWEEN_THEME_ID,
    nameEn = "Halloween",
    nameRu = "Хэллоуин",
    greetingTitleEn = "Happy Halloween!",
    greetingTitleRu = "С Хэллоуином!",
    greetingBodyEn = "Zero spooky connection drops tonight.",
    greetingBodyRu = "Никаких призрачных обрывов сети!",
    start = MonthDay(month = 10, day = 24),
    end = MonthDay(month = 11, day = 3),
    effect = SeasonalEffect.SPOOKY,
    pack = CustomThemePack(
        id = HALLOWEEN_THEME_ID,
        name = "Halloween",
        mode = "dark",
        colors = mapOf(
            "--background" to "#100b17",
            "--foreground" to "#f5f0ff",
            "--card" to "#191224",
            "--popover" to "#211730",
            "--primary" to "#fb923c",
            "--primary-foreground" to "#1d0c02",
            "--secondary" to "#261b38",
            "--muted" to "#1f162e",
            "--muted-foreground" to "#afa0c9",
            "--accent" to "#341f4a",
            "--accent-foreground" to "#fed7aa",
            "--border" to "#3a2954",
            "--input" to "#443163",
            "--sidebar" to "#0b0711",
            "--sidebar-accent" to "#1d142b",
            "--success" to "#4ade80",
            "--warning" to "#fbbf24",
            "--destructive" to "#f43f5e",
            "--info" to "#c084fc",
            "--radius" to "10px",
        ),
        builtIn = true,
    ),
)

val SEASONAL_THEMES: List<SeasonalThemeSpec> = listOf(
    NEW_YEAR_SEASONAL_THEME,
    VALENTINES_SEASONAL_THEME,
    SPRING_BLOSSOM_SEASONAL_THEME,
    SUMMER_SOLSTICE_SEASONAL_THEME,
    AUTUMN_SEASONAL_THEME,
    HALLOWEEN_SEASONAL_THEME,
)

fun seasonalThemeById(id: String): SeasonalThemeSpec? =
    SEASONAL_THEMES.firstOrNull { it.id.equals(id, ignoreCase = true) }

fun activeSeasonalThemeOn(date: MonthDay): SeasonalThemeSpec? =
    SEASONAL_THEMES.firstOrNull { it.isActiveOn(date) }

fun activeSeasonalThemeToday(): SeasonalThemeSpec? =
    activeSeasonalThemeOn(MonthDay.today())
