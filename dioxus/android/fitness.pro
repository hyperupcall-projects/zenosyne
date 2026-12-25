# Rust loads this class and calls run through JNI. R8 cannot see those uses.
-keep class dev.kofler.zenosyne.fitness.Fitness {
    public static java.lang.String run(android.content.Context, java.lang.String);
}
# Its native method is found by its name.
-keepclasseswithmembernames class dev.kofler.zenosyne.fitness.Engine {
    native <methods>;
}
# mapsforge makes the parts of a map theme and its symbols by name.
-keep class org.mapsforge.map.rendertheme.** { *; }
-keep class com.caverock.androidsvg.** { *; }
-dontwarn org.mapsforge.**
-dontwarn org.xmlpull.v1.**
