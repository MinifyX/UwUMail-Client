package app.uwumail

import android.content.Context

/** The Rust side (crates/uwumail-android). */
object UwuNative {
    init {
        System.loadLibrary("uwumail_native")
    }

    /** Connects the bridge and starts the mail engine for this process. */
    @JvmStatic
    external fun start(context: Context, bridge: Class<*>, dataDir: String, cacheDir: String)

    /** Lets the window set up Android's context for native libraries itself (tao does that once per process). */
    @JvmStatic
    external fun handOverContext()

    /** Android's Back: the window steps back one level, or UwUMail goes to the background. */
    @JvmStatic
    external fun back()

    /** Method name plus JSON, answered with JSON or null. Throws on errors. */
    @JvmStatic
    external fun call(method: String, payload: String): String?
}
