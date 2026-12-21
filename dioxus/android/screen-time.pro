# Screen time runs `pm suspend` through Shizuku's newProcess, which Shizuku
# keeps private and screentime/Suspender.kt reaches by reflection.
-keep class rikka.shizuku.Shizuku { *; }
-keep class rikka.shizuku.ShizukuRemoteProcess { *; }
# Named in the manifest and started by Android.
-keep class dev.kofler.zenosyne.screentime.** { *; }
