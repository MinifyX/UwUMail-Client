package app.uwumail

import android.Manifest
import android.annotation.SuppressLint
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.View
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AlertDialog
import androidx.activity.enableEdgeToEdge
import androidx.core.content.ContextCompat
import androidx.core.splashscreen.SplashScreen.Companion.installSplashScreen
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import java.util.concurrent.CountDownLatch
import java.util.concurrent.atomic.AtomicBoolean

class MainActivity : TauriActivity() {
    companion object {
        const val ACTION_OPEN_MESSAGE = "app.uwumail.OPEN_MESSAGE"
        const val ACTION_OPEN_APPROVAL = "app.uwumail.OPEN_APPROVAL"
        const val ACTION_OPEN_NEWS = "app.uwumail.OPEN_NEWS"
        const val ACTION_OPEN_SPACE_TASK = "app.uwumail.OPEN_SPACE_TASK"
        const val ACTION_PRM_CAPTURE = "app.uwumail.PRM_CAPTURE"
        const val ACTION_SPACE_CAPTURE = "app.uwumail.SPACE_CAPTURE"
        const val EXTRA_CONTACT_ID = "contactId"
        private const val REQUEST_PERMISSION = 2
        const val EXTRA_ITEM_ID = "itemId"
        const val EXTRA_SOURCE_ID = "sourceId"
        const val EXTRA_COLLECTION_ID = "collectionId"
        const val EXTRA_ACCOUNT_ID = "accountId"
        const val EXTRA_APPROVAL_ID = "approvalId"
        const val EXTRA_TASK_ID = "taskId"
        const val EXTRA_YEAR = "year"
        const val EXTRA_THREAD_ID = "threadId"
        const val EXTRA_MESSAGE_ID = "messageId"
        const val EXTRA_TOKEN = "token"
        private const val SPLASH_AT_MOST_MS = 4000L

        /** Whether a window was already created in this process. */
        private var hosted = false

        /** Whether UwUMail is on screen (then new mail doesn't ring). */
        @Volatile
        var visible = false
            private set
    }

    @Volatile
    private var uiReady = false

    /** The yes/no question on screen, if any. */
    private var question: AlertDialog? = null

    @SuppressLint("MissingSuperCall")
    override fun onCreate(savedInstanceState: Bundle?) {
        if (hosted) {
            // Android closed the window while the mail service kept the process
            // running. The web view can't be attached to a new window, so start
            // UwUMail fresh; the service comes back with it. The process ends
            // inside restart(), before the window would need super.onCreate.
            Relaunch.restart(this, intent)
            return
        }
        hosted = true

        installSplashScreen().setKeepOnScreenCondition { !uiReady }
        Handler(Looper.getMainLooper()).postDelayed({ uiReady = true }, SPLASH_AT_MOST_MS)
        enableEdgeToEdge()
        UwuNative.handOverContext()
        super.onCreate(savedInstanceState)
        UwuBridge.attach(this)
        applyPrivacy()

        // Keep the web view between the status bar, the navigation bar and the keyboard.
        val content = findViewById<View>(android.R.id.content)
        ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
            val bars = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime(),
            )
            view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
            WindowInsetsCompat.CONSUMED
        }

        // Back on the first screen puts UwUMail in the background instead of closing it.
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                moveTaskToBack(true)
            }
        })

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

    /** With the app lock on, Recents shows an empty card instead of the last screen (Android 13+). Main thread only. */
    fun applyPrivacy() {
        if (Build.VERSION.SDK_INT >= 33) setRecentsScreenshotEnabled(!Prefs.appLock(this))
    }

    /** The UI has drawn its first screen: let the splash go. */
    fun uiReady() {
        uiReady = true
    }

    /** Colors the areas behind the status and navigation bars like the app. */
    fun setSystemBars(dark: Boolean, background: String) {
        runOnUiThread {
            val color = try {
                Color.parseColor(background)
            } catch (error: IllegalArgumentException) {
                if (dark) Color.BLACK else Color.WHITE
            }
            window.decorView.setBackgroundColor(color)
            findViewById<View>(android.R.id.content).setBackgroundColor(color)
            WindowCompat.getInsetsController(window, window.decorView).apply {
                isAppearanceLightStatusBars = !dark
                isAppearanceLightNavigationBars = !dark
            }
        }
    }

    fun requestNotificationPermission() {
        if (Build.VERSION.SDK_INT < 33) return
        if (ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) return
        runOnUiThread { requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1) }
    }

    private var permissionAnswer: CountDownLatch? = null

    /** Asks for the call log (switching it on in PRM's settings). Blocks the calling (background) thread. */
    fun requestCallLog(): Boolean = requestPermissionBlocking(Manifest.permission.READ_CALL_LOG)

    /** Asks for a permission unless it is granted. Blocks the calling (background) thread. */
    fun requestPermissionBlocking(permission: String): Boolean {
        if (ContextCompat.checkSelfPermission(this, permission) == PackageManager.PERMISSION_GRANTED) return true
        val done = CountDownLatch(1)
        permissionAnswer = done
        runOnUiThread { requestPermissions(arrayOf(permission), REQUEST_PERMISSION) }
        // Android may never answer (window gone); after a while it counts as "no".
        done.await(2, java.util.concurrent.TimeUnit.MINUTES)
        return ContextCompat.checkSelfPermission(this, permission) == PackageManager.PERMISSION_GRANTED
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == REQUEST_PERMISSION) permissionAnswer?.countDown()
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
