package app.uwumail

import android.Manifest
import android.annotation.SuppressLint
import android.app.AlertDialog
import android.app.NativeActivity
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.view.WindowInsetsController
import android.window.OnBackInvokedDispatcher
import java.util.concurrent.CountDownLatch
import java.util.concurrent.atomic.AtomicBoolean

/**
 * The window: Android's NativeActivity, in which the Rust library (`android_main` in
 * apps/native/src/lib.rs) runs the Slint interface. The mail engine already runs for the whole
 * process (see [UwuApplication]); everything around it is the same as in the Tauri app.
 */
class MainActivity : NativeActivity() {
    companion object {
        const val ACTION_OPEN_MESSAGE = "app.uwumail.OPEN_MESSAGE"
        const val ACTION_OPEN_APPROVAL = "app.uwumail.OPEN_APPROVAL"
        const val ACTION_OPEN_NEWS = "app.uwumail.OPEN_NEWS"
        const val EXTRA_ITEM_ID = "itemId"
        const val EXTRA_SOURCE_ID = "sourceId"
        const val EXTRA_COLLECTION_ID = "collectionId"
        const val EXTRA_ACCOUNT_ID = "accountId"
        const val EXTRA_APPROVAL_ID = "approvalId"
        const val EXTRA_THREAD_ID = "threadId"
        const val EXTRA_MESSAGE_ID = "messageId"
        const val EXTRA_TOKEN = "token"

        /** Whether a window was already created in this process. */
        private var hosted = false

        /** Whether UwUMail is on screen (then new mail doesn't ring). */
        @Volatile
        var visible = false
            private set
    }

    /** The yes/no question on screen, if any. */
    private var question: AlertDialog? = null

    @SuppressLint("MissingSuperCall")
    override fun onCreate(savedInstanceState: Bundle?) {
        if (hosted) {
            // Android closed the window while the mail service kept the process running. Slint
            // sets up its platform once per process, and super.onCreate would start a second
            // android_main, so start UwUMail fresh; the service comes back with it. The process
            // ends inside restart(), before Android would miss the super call.
            Relaunch.restart(this, intent)
            return
        }
        hosted = true
        // android-activity sets up ndk-context for the window and aborts if it is set already.
        UwuNative.handOverContext()
        super.onCreate(savedInstanceState)
        UwuBridge.attach(this)
        applyPrivacy()
        // Ahead of Slint's own callback, which would only finish() the window when the focused
        // element doesn't take the key: the interface steps back itself (UwuNative.back).
        if (Build.VERSION.SDK_INT >= 33) {
            onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_OVERLAY) {
                UwuNative.back()
            }
        }
        Launch.handle(this, intent)
        // Registers the accounts with the UnifiedPush distributor again, as its docs ask for at
        // every start, in case it changed or was uninstalled.
        Push.refresh(this)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        Launch.handle(this, intent)
    }

    override fun onResume() {
        super.onResume()
        visible = true
        UwuBridge.attach(this)
        Notifications.clearMail(this)
        MailWatchService.start(this)
    }

    override fun onPause() {
        visible = false
        super.onPause()
    }

    override fun onStop() {
        // A question left open in the background counts as "no", so it can't be answered past the app lock.
        question?.dismiss()
        super.onStop()
    }

    override fun onDestroy() {
        visible = false
        UwuBridge.attach(null)
        super.onDestroy()
    }

    /** Set while this window ends on purpose (see [Relaunch]). */
    var ending = false

    /** Back before Android 13 (from 13 on: the callback in onCreate). */
    @Deprecated("OnBackInvokedDispatcher from Android 13 on")
    override fun onBackPressed() {
        UwuNative.back()
    }

    /** Back on the mail list: into the background instead of closing, as in the Tauri app. */
    fun toBackground() {
        runOnUiThread { moveTaskToBack(true) }
    }

    /** Slint's Android backend answers a Back nothing took with finish(); see [toBackground]. */
    override fun finish() {
        if (ending) super.finish() else moveTaskToBack(true)
    }

    /** With the app lock on, Recents shows an empty card instead of the last screen (Android 13+). Main thread only. */
    fun applyPrivacy() {
        if (Build.VERSION.SDK_INT >= 33) setRecentsScreenshotEnabled(!Prefs.appLock(this))
    }

    /** Kept for the bridge: the system splash goes away with the first frame by itself. */
    fun uiReady() {}

    /** Colors the areas behind the status and navigation bars like the app. */
    fun setSystemBars(dark: Boolean, background: String) {
        runOnUiThread {
            val color = try {
                Color.parseColor(background)
            } catch (error: IllegalArgumentException) {
                if (dark) Color.BLACK else Color.WHITE
            }
            window.decorView.setBackgroundColor(color)
            if (Build.VERSION.SDK_INT >= 30) {
                val light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
                    WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
                window.insetsController?.setSystemBarsAppearance(if (dark) 0 else light, light)
            }
        }
    }

    fun requestNotificationPermission() {
        if (Build.VERSION.SDK_INT < 33) return
        if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) return
        runOnUiThread { requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1) }
    }

    /** A native yes/no dialog. Blocks the calling (background) thread until it's answered. */
    fun confirm(title: String, message: String, ok: String, cancel: String): Boolean {
        val answer = AtomicBoolean(false)
        val done = CountDownLatch(1)
        runOnUiThread {
            if (isFinishing || isDestroyed) {
                done.countDown()
                return@runOnUiThread
            }
            question = AlertDialog.Builder(this)
                .setTitle(title)
                .setMessage(message)
                .setPositiveButton(ok) { _, _ -> answer.set(true) }
                .setNegativeButton(cancel, null)
                .setOnDismissListener {
                    question = null
                    done.countDown()
                }
                .show()
        }
        done.await()
        return answer.get()
    }
}
