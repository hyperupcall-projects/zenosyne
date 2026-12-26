# Rust loads this class and calls run through JNI. R8 cannot see those uses.
-keep class dev.kofler.zenosyne.notes.NotesStorage {
    public static java.lang.String run(android.content.Context, java.lang.String);
}

-keep class dev.kofler.zenosyne.input.MediaInput {
    public static java.lang.String run(android.content.Context, java.lang.String);
}

-keep class dev.kofler.zenosyne.assist.Assist {
    public static java.lang.String run(android.content.Context, java.lang.String);
}
# Its native method is found by its name.
-keepclasseswithmembernames class dev.kofler.zenosyne.assist.Assist {
    native <methods>;
}
