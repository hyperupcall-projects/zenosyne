package dev.kofler.zenosyne.widget

import android.appwidget.AppWidgetManager
import android.content.Context
import android.content.Intent
import android.widget.RemoteViews
import android.widget.RemoteViewsService
import dev.kofler.zenosyne.R

/** Supplies either the all-day lane or the scrollable hourly timeline. */
class DayWidgetService : RemoteViewsService() {
    override fun onGetViewFactory(intent: Intent): RemoteViewsFactory =
        Factory(
            applicationContext,
            intent.getIntExtra(
                AppWidgetManager.EXTRA_APPWIDGET_ID,
                AppWidgetManager.INVALID_APPWIDGET_ID,
            ),
            intent.getBooleanExtra(EXTRA_ALL_DAY, false),
        )

    private class Factory(
        private val context: Context,
        private val widgetId: Int,
        private val allDay: Boolean,
    ) : RemoteViewsFactory {
        private var day: WidgetDay? = null
        private var renderer: DayRenderer? = null

        override fun onCreate() = Unit

        override fun onDataSetChanged() {
            val snapshot = WidgetSnapshot.load(context)
            day = snapshot.day
            renderer = DayWidgetProvider.rendererFor(context, snapshot, widgetId)
        }

        override fun onDestroy() = Unit

        override fun getCount(): Int = renderer?.let { if (allDay) it.allDayCount else 24 } ?: 0

        override fun getViewTypeCount(): Int = 1

        override fun getItemId(position: Int): Long = position.toLong()

        override fun hasStableIds(): Boolean = false

        override fun getLoadingView(): RemoteViews =
            RemoteViews(context.packageName, if (allDay) R.layout.day_widget_all_day_row else R.layout.day_widget_hour_row)

        override fun getViewAt(position: Int): RemoteViews {
            val views = getLoadingView()
            val day = day ?: return views
            val renderer = renderer ?: return views
            val row = if (allDay) {
                renderer.drawAllDayRow(position, context.getString(R.string.day_widget_all_day))
            } else {
                renderer.drawHour(position)
            }
            views.setImageViewBitmap(R.id.day_widget_row_image, row.bitmap)
            views.setOnClickFillInIntent(R.id.day_widget_row, dayIntent(day))
            views.removeAllViews(R.id.day_widget_row_targets)
            for (hit in row.hits) {
                val target = RemoteViews(context.packageName, R.layout.day_widget_target)
                // The outer and inner padding place and size the hit rectangle in
                // the same pixels as the bitmap, including on pre-Android 12 hosts.
                target.setViewPadding(R.id.day_widget_target_offset, hit.box.left, hit.box.top, 0, 0)
                target.setViewPadding(R.id.day_widget_target, 0, 0, hit.box.width(), hit.box.height())
                target.setContentDescription(R.id.day_widget_target, hit.label)
                target.setOnClickFillInIntent(
                    R.id.day_widget_target,
                    dayIntent(day, hit.entry.takeIf { it.id.isNotEmpty() }),
                )
                views.addView(R.id.day_widget_row_targets, target)
            }
            return views
        }
    }

    companion object {
        internal const val EXTRA_ALL_DAY = "all-day"
    }
}

internal fun dayIntent(day: WidgetDay, entry: WidgetEntry? = null): Intent = Intent()
    .putExtra("kind", if (entry == null) "widget-day" else "widget-event")
    .putExtra("day", day.day)
    .apply {
        if (entry != null) {
            putExtra("id", entry.id)
            putExtra("calendar", entry.calendar)
        }
    }
