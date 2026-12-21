package dev.kofler.zenosyne.screentime

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.view.View
import android.widget.RemoteViews
import dev.kofler.zenosyne.R

/** Today's screen time on the home screen. */
class ScreenTimeWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) = Widgets.update(context)
}

/** Focus on the home screen, with a button to start or end a session. */
class FocusWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) = Widgets.update(context)
}

internal object Widgets {
    private val ROWS = listOf(
        Triple(R.id.screen_time_widget_name_1, R.id.screen_time_widget_time_1, R.id.screen_time_widget_bar_1),
        Triple(R.id.screen_time_widget_name_2, R.id.screen_time_widget_time_2, R.id.screen_time_widget_bar_2),
        Triple(R.id.screen_time_widget_name_3, R.id.screen_time_widget_time_3, R.id.screen_time_widget_bar_3),
    )
    private val ROW_IDS = listOf(R.id.screen_time_widget_row_1, R.id.screen_time_widget_row_2, R.id.screen_time_widget_row_3)
    private var lastUsage = 0L
    private var cachedToday: Map<String, Long> = emptyMap()

    /** Redraws both widgets, if any are placed. Reads usage at most once a minute. */
    fun update(context: Context) {
        val manager = AppWidgetManager.getInstance(context)
        val screenIds = manager.getAppWidgetIds(ComponentName(context, ScreenTimeWidget::class.java))
        val focusIds = manager.getAppWidgetIds(ComponentName(context, FocusWidget::class.java))
        if (screenIds.isEmpty() && focusIds.isEmpty()) return
        Store.init(context)
        val dark = context.dark()
        val ink = if (dark) 0xFFF2F2F5.toInt() else 0xFF15171C.toInt()
        val muted = if (dark) 0xFFA2A6B0.toInt() else 0xFF5D6270.toInt()
        val surface = if (dark) 0xFF23262E.toInt() else 0xFFFFFFFF.toInt()
        val open = openApp(context)
        if (screenIds.isNotEmpty()) {
            val views = RemoteViews(context.packageName, R.layout.screen_time_widget)
            views.setInt(R.id.screen_time_widget_background, "setColorFilter", surface)
            views.setTextColor(R.id.screen_time_widget_label, muted)
            views.setTextColor(R.id.screen_time_widget_total, ink)
            views.setTextColor(R.id.screen_time_widget_change, muted)
            views.setTextColor(R.id.screen_time_widget_footer, muted)
            val apps = today(context)
            val total = apps.values.sum()
            views.setTextViewText(R.id.screen_time_widget_total, durationLabel(total))
            views.setTextViewText(R.id.screen_time_widget_change, change(total))
            val top = apps.entries.sortedByDescending { it.value }.take(3)
            val most = top.firstOrNull()?.value?.coerceAtLeast(1) ?: 1
            ROWS.forEachIndexed { index, (name, time, bar) ->
                val entry = top.getOrNull(index)
                views.setViewVisibility(ROW_IDS[index], if (entry == null) View.GONE else View.VISIBLE)
                if (entry != null) {
                    views.setTextViewText(name, label(context, entry.key))
                    views.setTextColor(name, ink)
                    views.setTextViewText(time, durationLabel(entry.value))
                    views.setTextColor(time, muted)
                    views.setProgressBar(bar, 1000, (entry.value * 1000 / most).toInt(), false)
                }
            }
            val (videos, blocked) = Store.read { state ->
                val day = state.days[Store.today()]
                (day?.videoCount() ?: 0L) to (day?.blocked?.values?.sum() ?: 0)
            }
            views.setTextViewText(R.id.screen_time_widget_footer, buildList {
                if (videos > 0) add("$videos short ${if (videos == 1L) "video" else "videos"}")
                if (blocked > 0) add("$blocked blocked")
                if (isEmpty()) add(if (Usage.hasAccess(context)) "Tap for details" else "Open Zenosyne to allow usage access")
            }.joinToString(" · "))
            views.setOnClickPendingIntent(R.id.screen_time_widget_root, open)
            screenIds.forEach { manager.updateAppWidget(it, views) }
        }
        if (focusIds.isNotEmpty()) {
            val views = RemoteViews(context.packageName, R.layout.focus_widget)
            views.setInt(R.id.focus_widget_background, "setColorFilter", surface)
            views.setTextColor(R.id.focus_widget_label, muted)
            views.setTextColor(R.id.focus_widget_value, ink)
            views.setTextColor(R.id.focus_widget_detail, muted)
            val now = System.currentTimeMillis()
            val rules = Store.rules
            val (active, until, focusMs, blocked) = Store.read { state ->
                val day = state.days[Store.today()]
                val live = if (state.focusActive(now)) now - state.focusStarted else 0L
                listOf(if (state.focusActive(now)) 1L else 0L, state.focusUntil, (day?.focusMs ?: 0L) + live,
                    (day?.focusBlocked ?: 0).toLong())
            }
            val streak = streak()
            if (active == 1L) {
                views.setTextViewText(R.id.focus_widget_value, "Until ${clockLabel(until, rules.twentyFourHour)}")
                views.setTextViewText(R.id.focus_widget_detail,
                    "Focused ${durationLabel(focusMs)} today" + if (blocked > 0) " · $blocked blocked" else "")
                views.setTextViewText(R.id.focus_widget_button, "End focus")
                views.setOnClickPendingIntent(R.id.focus_widget_button, broadcast(context, ScreenTimeReceiver.FOCUS_STOP))
            } else {
                views.setTextViewText(R.id.focus_widget_value, durationLabel(focusMs))
                views.setTextViewText(R.id.focus_widget_detail,
                    if (streak > 0) "Focused today · $streak-day streak" else "Focused today")
                views.setTextViewText(R.id.focus_widget_button, "Focus for ${rules.focus.minutes} min")
                views.setOnClickPendingIntent(R.id.focus_widget_button, broadcast(context, ScreenTimeReceiver.FOCUS_START))
            }
            views.setOnClickPendingIntent(R.id.focus_widget_root, open)
            focusIds.forEach { manager.updateAppWidget(it, views) }
        }
    }

    private fun today(context: Context): Map<String, Long> {
        val now = System.currentTimeMillis()
        if (now - lastUsage > 60_000 || Store.date(lastUsage) != Store.date(now)) {
            cachedToday = if (Usage.hasAccess(context)) Usage.today(context)
            else Store.read { state -> state.days[Store.today()]?.apps?.mapValues { it.value[0] } ?: emptyMap() }
            lastUsage = now
        }
        return cachedToday
    }

    private fun change(total: Long): String {
        val days = Store.read { state -> state.history.entries.sortedBy { it.key }.takeLast(7) }
        val totals = days.map { (_, day) ->
            day.optJSONObject("apps")?.let { apps -> apps.keys().asSequence().sumOf { apps.optJSONObject(it)?.optLong("ms") ?: 0L } } ?: 0L
        }.filter { it > 0 }
        if (totals.isEmpty()) return "today"
        val average = totals.sum() / totals.size
        return "today · ${durationLabel(average)} daily average"
    }

    private fun streak(): Int = Store.read { state ->
        var streak = 0
        var at = System.currentTimeMillis()
        if ((state.days[Store.date(at)]?.focusCompleted ?: 0) == 0) at -= 24 * 3600_000L
        while ((state.days[Store.date(at)]?.focusCompleted ?: 0) > 0) {
            streak++
            at -= 24 * 3600_000L
        }
        streak
    }

    private fun label(context: Context, pkg: String): String = runCatching {
        val pm = context.packageManager
        pm.getApplicationInfo(pkg, 0).loadLabel(pm).toString()
    }.getOrDefault(pkg.substringAfterLast('.'))

    private fun openApp(context: Context): PendingIntent? {
        val launch = context.packageManager.getLaunchIntentForPackage(context.packageName) ?: return null
        return PendingIntent.getActivity(context, 1, launch, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    }

    private fun broadcast(context: Context, action: String): PendingIntent = PendingIntent.getBroadcast(
        context, action.hashCode(), Intent(context, ScreenTimeReceiver::class.java).setAction(action),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
}
