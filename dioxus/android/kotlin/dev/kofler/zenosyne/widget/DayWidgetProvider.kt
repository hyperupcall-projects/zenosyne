package dev.kofler.zenosyne.widget

import android.app.AlarmManager
import android.app.PendingIntent
import android.app.job.JobScheduler
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.TypedValue
import android.view.View
import android.widget.RemoteViews
import dev.kofler.zenosyne.Fonts
import dev.kofler.zenosyne.R
import dev.kofler.zenosyne.shortcuts.ShortcutActivity
import java.util.Calendar
import java.util.Date
import kotlin.math.roundToInt

class DayWidgetProvider : AppWidgetProvider() {
    override fun onReceive(context: Context, intent: Intent) {
        super.onReceive(context, intent)
        when (intent.action) {
            ACTION_DATA_CHANGED -> redraw(context)
            ACTION_TICK -> {
                scheduleTick(context)
                redraw(context)
            }
        }
    }

    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        scheduleTick(context)
        WidgetRefreshService.schedule(context)
        redraw(context)
    }

    override fun onAppWidgetOptionsChanged(
        context: Context,
        manager: AppWidgetManager,
        id: Int,
        options: Bundle,
    ) {
        updateAll(context)
        // The rows are drawn for the widget's width, and the launcher is still
        // rebuilding the list at this point, so asking right away is lost.
        val pending = goAsync()
        val handler = Handler(Looper.getMainLooper())
        handler.postDelayed({
            manager.notifyAppWidgetViewDataChanged(id, R.id.day_widget_list)
            manager.notifyAppWidgetViewDataChanged(id, R.id.day_widget_all_day_list)
        }, SCROLL_DELAY_MILLIS)
        // The rebuilt list starts back at the top.
        handler.postDelayed({
            val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            val views = RemoteViews(context.packageName, R.layout.day_widget)
            views.setScrollPosition(R.id.day_widget_list, prefs.getInt("position-$id", 0))
            manager.partiallyUpdateAppWidget(id, views)
            pending.finish()
        }, SCROLL_RETRY_MILLIS)
    }

    override fun onEnabled(context: Context) {
        scheduleTick(context)
        WidgetRefreshService.schedule(context)
    }

    override fun onDisabled(context: Context) {
        context.getSystemService(AlarmManager::class.java).cancel(tickIntent(context))
        context.getSystemService(JobScheduler::class.java).cancel(WidgetRefreshService.JOB_ID)
    }

    private fun redraw(context: Context) {
        val snapshot = updateAll(context)
        redrawRows(context)
        val data = snapshot.day ?: return
        val positions = ids(context).associateWith { scrollPosition(context, it, snapshot, data) }
            .filterValues { it != null }
        if (positions.isEmpty()) return
        // Refreshing the rows cancels a scroll in progress, and a list that has to
        // reconnect to this process ignores one, so it is sent again later.
        val pending = goAsync()
        val handler = Handler(Looper.getMainLooper())
        val scroll = Runnable {
            positions.forEach { (id, position) ->
                val views = RemoteViews(context.packageName, R.layout.day_widget)
                views.setScrollPosition(R.id.day_widget_list, position!!)
                manager(context).partiallyUpdateAppWidget(id, views)
            }
        }
        handler.postDelayed(scroll, SCROLL_DELAY_MILLIS)
        handler.postDelayed({
            scroll.run()
            pending.finish()
        }, SCROLL_RETRY_MILLIS)
    }

    companion object {
        const val ACTION_DATA_CHANGED = "dev.kofler.zenosyne.widget.DATA_CHANGED"
        private const val ACTION_TICK = "dev.kofler.zenosyne.widget.TICK"
        private const val PREFS = "day_widget"
        private const val TICK_MILLIS = 5 * 60 * 1000L
        private const val HEADER_AND_FOOTER_DP = 86
        private const val SCROLLS_PER_HOUR = 2
        private const val SCROLL_DELAY_MILLIS = 1500L
        private const val SCROLL_RETRY_MILLIS = 6000L

        private val manager = { context: Context -> AppWidgetManager.getInstance(context) }

        private fun ids(context: Context): IntArray = manager(context).getAppWidgetIds(
            ComponentName(context, DayWidgetProvider::class.java),
        )

        private fun redrawRows(context: Context) {
            val ids = ids(context)
            manager(context).notifyAppWidgetViewDataChanged(ids, R.id.day_widget_list)
            manager(context).notifyAppWidgetViewDataChanged(ids, R.id.day_widget_all_day_list)
        }

        /** Launchers report the narrowest width for portrait, the widest for landscape. */
        private fun widthDp(context: Context, id: Int): Int {
            val landscape = context.resources.configuration.orientation ==
                Configuration.ORIENTATION_LANDSCAPE
            return manager(context).getAppWidgetOptions(id).getInt(
                if (landscape) {
                    AppWidgetManager.OPTION_APPWIDGET_MAX_WIDTH
                } else {
                    AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH
                },
            ).takeIf { it > 0 } ?: 300
        }

        internal fun rendererFor(context: Context, snapshot: WidgetSnapshot, id: Int): DayRenderer? {
            val data = snapshot.day ?: return null
            val style = snapshot.style ?: return null
            val metrics = context.resources.displayMetrics
            return DayRenderer(
                data,
                style,
                (widthDp(context, id) * metrics.density).roundToInt().coerceAtLeast(1),
                metrics.density,
                context.resources.configuration.fontScale,
                Fonts.sans(context, 600),
                Fonts.sans(context),
            )
        }

        private fun updateAll(context: Context): WidgetSnapshot {
            val snapshot = WidgetSnapshot.load(context)
            ids(context).forEach { id ->
                manager(context).updateAppWidget(id, views(context, id, snapshot))
            }
            return snapshot
        }

        private fun views(context: Context, id: Int, snapshot: WidgetSnapshot): RemoteViews {
            val data = snapshot.day
            val style = snapshot.style
            val views = RemoteViews(context.packageName, R.layout.day_widget)
            val colors = style?.colors
            if (colors != null) {
                val today = data == null || data.nowMinutes() != null
                val gutter = (style.gutter * context.resources.displayMetrics.density).roundToInt()
                views.setViewPadding(R.id.day_widget_date_column, gutter, 0, 0, 0)
                views.setInt(R.id.day_widget_background, "setColorFilter", colors.surface)
                views.setInt(R.id.day_widget_header_edge, "setBackgroundColor", colors.edgeStrong)
                views.setInt(R.id.day_widget_date_edge, "setBackgroundColor", colors.edge)
                views.setInt(R.id.day_widget_header_shade, "setImageAlpha", Color.alpha(colors.headerShade))
                views.setInt(R.id.day_widget_title, "setBackgroundColor", if (today) colors.today else colors.surface)
                views.setTextColor(R.id.day_widget_title, if (today) colors.onToday else colors.text)
                views.setInt(R.id.day_widget_add_background, "setColorFilter", colors.accent)
                views.setInt(R.id.day_widget_add_icon, "setColorFilter", colors.onAccent)
                views.setTextColor(R.id.day_widget_updated, colors.muted)
                views.setTextColor(R.id.day_widget_empty, colors.muted)
            }
            views.setTextViewText(R.id.day_widget_title, data?.heading ?: WidgetDay.heading(Date()))
            views.setTextViewText(R.id.day_widget_updated, data?.let { "Updated ${it.updated}" }.orEmpty())

            val allDayHeight = allDayHeight(context, id, data)
            views.setViewVisibility(R.id.day_widget_all_day_lane, if (allDayHeight > 0f) View.VISIBLE else View.GONE)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                views.setViewLayoutHeight(R.id.day_widget_all_day_lane, allDayHeight, TypedValue.COMPLEX_UNIT_DIP)
            }

            val mutable = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0
            val template = shortcutIntent(context, 1, Intent(), mutable)
            for ((listId, allDay) in listOf(R.id.day_widget_list to false, R.id.day_widget_all_day_list to true)) {
                val list = Intent(context, DayWidgetService::class.java)
                    .putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, id)
                    .putExtra(DayWidgetService.EXTRA_ALL_DAY, allDay)
                // A separate factory for each widget and each lane.
                list.data = Uri.parse(list.toUri(Intent.URI_INTENT_SCHEME))
                views.setRemoteAdapter(listId, list)
                views.setPendingIntentTemplate(listId, template)
            }
            views.setEmptyView(R.id.day_widget_list, R.id.day_widget_empty)

            val open = openAppIntent(context, 0, PendingIntent.FLAG_IMMUTABLE)
            val openDay = if (data == null) open else shortcutIntent(context, id, dayIntent(data), PendingIntent.FLAG_IMMUTABLE)
            views.setOnClickPendingIntent(R.id.day_widget_root, open)
            views.setOnClickPendingIntent(R.id.day_widget_header, openDay)
            views.setOnClickPendingIntent(R.id.day_widget_footer, open)
            views.setOnClickPendingIntent(R.id.day_widget_empty, open)
            views.setOnClickPendingIntent(R.id.day_widget_add, open)
            return views
        }

        private fun shortcutIntent(context: Context, request: Int, intent: Intent, flags: Int): PendingIntent {
            // The template and the date header keep separate PendingIntents.
            intent.action = if (intent.hasExtra("day")) "dev.kofler.zenosyne.widget.OPEN_DAY"
                else "dev.kofler.zenosyne.widget.OPEN_ROW"
            return PendingIntent.getActivity(
                context, request, intent.setClass(context, ShortcutActivity::class.java),
                flags or PendingIntent.FLAG_UPDATE_CURRENT,
            )
        }

        /**
         * Follows the clock, but only at the start of each hour: anything more
         * often would pull the list away from wherever the user has scrolled
         * it. A list that had to reconnect to this process drops the scroll, so
         * it gets a second chance on the following redraw.
         */
        private fun scrollPosition(
            context: Context,
            id: Int,
            snapshot: WidgetSnapshot,
            data: WidgetDay,
        ): Int? {
            val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            val stamp = "${data.day}-${Calendar.getInstance().get(Calendar.HOUR_OF_DAY)}"
            val key = "scrolled-$id"
            val countKey = "scroll-count-$id"
            val count = if (prefs.getString(key, null) == stamp) prefs.getInt(countKey, 0) else 0
            if (count >= SCROLLS_PER_HOUR) return null
            val renderer = rendererFor(context, snapshot, id) ?: return null
            val hour = renderer.scrollHour()
            // The list only scrolls until the row comes into view, so a row lands
            // on the bottom edge going down and on the top edge going up. Going
            // down, aim past the hour to leave it near the top.
            val going = hour + visibleHours(context, id, data) - 2
            val lastKey = "position-$id"
            val last = prefs.getInt(lastKey, 0)
            val target = if (going >= last) going else hour
            val position = target.coerceIn(0, 23)
            prefs.edit()
                .putString(key, stamp)
                .putInt(countKey, count + 1)
                .putInt(lastKey, position)
                .apply()
            return position
        }

        private fun allDayHeight(context: Context, id: Int, data: WidgetDay?): Float {
            if (data == null) return 0f
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return ALL_DAY_ROW_DP
            val rows = (widgetHeight(context, id) / (4 * ALL_DAY_ROW_DP)).toInt().coerceAtLeast(1)
            return minOf(data.allDay.size.coerceAtLeast(1), rows) * ALL_DAY_ROW_DP
        }

        private fun visibleHours(context: Context, id: Int, data: WidgetDay): Int =
            ((widgetHeight(context, id) - HEADER_AND_FOOTER_DP - allDayHeight(context, id, data)) /
                HOUR_HEIGHT_DP).toInt().coerceAtLeast(1)

        private fun widgetHeight(context: Context, id: Int): Int {
            val options = manager(context).getAppWidgetOptions(id)
            val landscape = context.resources.configuration.orientation ==
                Configuration.ORIENTATION_LANDSCAPE
            return options.getInt(
                if (landscape) AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT
                else AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT,
            )
        }

        private fun openAppIntent(context: Context, request: Int, flags: Int): PendingIntent {
            // The launcher's own intent, so this resumes the task the app is in.
            val launch = context.packageManager.getLaunchIntentForPackage(context.packageName)
                ?: Intent()
            return PendingIntent.getActivity(
                context,
                request,
                launch,
                flags or PendingIntent.FLAG_UPDATE_CURRENT,
            )
        }

        private fun tickIntent(context: Context): PendingIntent = PendingIntent.getBroadcast(
            context,
            0,
            Intent(context, DayWidgetProvider::class.java).setAction(ACTION_TICK),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )

        /** Moves the now line. Not a wakeup alarm: nobody sees it while the screen is off. */
        private fun scheduleTick(context: Context) {
            val now = System.currentTimeMillis()
            context.getSystemService(AlarmManager::class.java).set(
                AlarmManager.RTC,
                now - now % TICK_MILLIS + TICK_MILLIS,
                tickIntent(context),
            )
        }
    }
}
