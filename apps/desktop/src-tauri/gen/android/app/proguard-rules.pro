# Called from Rust through JNI, so R8 must keep the names.
-keep class app.uumail.UwuBridge { *; }
-keep class app.uumail.UwuNative { *; }
