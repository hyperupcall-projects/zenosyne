package dev.kofler.zenosyne.widget

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import dev.kofler.zenosyne.AppLog

/** Syncs today's calendar for the widget while the app is closed. */
class WidgetRefreshService : JobService() {
    override fun onStartJob(params: JobParameters): Boolean {
        Thread {
            val done = runCatching {
                System.loadLibrary("main")
                nativeRefresh(applicationContext)
            }.onFailure { AppLog.e(this, TAG, "Could not refresh the widget", it) }.getOrDefault(false)
            // The native side redraws the widget itself whenever the day changed.
            AppLog.i(this, TAG, if (done) "Refreshed" else "Refresh failed; retrying later")
            jobFinished(params, !done)
        }.start()
        return true
    }

    /** The sync finishes its own writes; a stopped job simply runs again later. */
    override fun onStopJob(params: JobParameters): Boolean = true

    private external fun nativeRefresh(context: Context): Boolean

    companion object {
        const val JOB_ID = 7301
        private const val WAKE_JOB_ID = 7302
        private const val TAG = "ZenosyneWidget"
        private const val PERIOD_MILLIS = 30 * 60 * 1000L

        /** Runs even without a widget. The receipt preserves the offline Stop time. */
        fun recordWakeups(context: Context) {
            val scheduler = context.getSystemService(JobScheduler::class.java)
            if (scheduler.getPendingJob(WAKE_JOB_ID) != null) return
            scheduler.schedule(
                JobInfo.Builder(WAKE_JOB_ID, ComponentName(context, WidgetRefreshService::class.java))
                    .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                    .setPersisted(true)
                    .build(),
            )
        }

        fun schedule(context: Context) {
            val scheduler = context.getSystemService(JobScheduler::class.java)
            if (scheduler.getPendingJob(JOB_ID) != null) return
            scheduler.schedule(
                JobInfo.Builder(JOB_ID, ComponentName(context, WidgetRefreshService::class.java))
                    .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                    .setPeriodic(PERIOD_MILLIS)
                    .build(),
            )
        }
    }
}
