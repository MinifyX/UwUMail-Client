# Called from Rust through JNI, so R8 must keep the names.
-keep class app.uwumail.UwuBridge { *; }
-keep class app.uwumail.UwuNative { *; }
-keep class app.uwumail.BodyView { *; }
-keep class app.uwumail.MainActivity { *; }
# ML Kit finds its parts by reflection (no-argument constructors of its registrars).
-keep class com.google.mlkit.** implements com.google.firebase.components.ComponentRegistrar { <init>(); }
-keep class com.google.mlkit.** implements com.google.mlkit.common.sdkinternal.ComponentRegistrar { <init>(); }
