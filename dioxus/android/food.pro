# Rust loads this class and calls run through JNI. R8 cannot see those uses.
-keep class dev.kofler.zenosyne.food.Barcodes {
    public static java.lang.String run(android.content.Context, java.lang.String, byte[]);
}
# Rust uses ONNX Runtime's library directly, not its classes. They stay, because
# its own rules keep them, but nothing starts them; see AndroidManifest.xml.
-dontwarn ai.onnxruntime.**
