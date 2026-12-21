package app.uwumail

import android.app.Application
import org.json.JSONObject
import java.lang.ref.WeakReference

/**
 * Everything Rust asks Android for. Called from any thread with a method name
 * and JSON; answers with a string (often JSON) or null.
 */
object UwuBridge {
    private lateinit var app: Application

    @Volatile
    private var activity = WeakReference<MainActivity>(null)

    fun init(application: Application) {
        app = application
    }

    fun attach(mainActivity: MainActivity?) {
        activity = WeakReference(mainActivity)
    }

    @JvmStatic
    fun call(method: String, payload: String): String? {
        val args = if (payload.isEmpty()) JSONObject() else JSONObject(payload)
        return when (method) {
            "secretSet" -> {
                Secrets.set(app, args.getString("account"), args.getString("value"))
                null
            }
            "secretGet" -> Secrets.get(app, args.getString("account"))
            "secretDelete" -> {
                Secrets.delete(app, args.getString("account"))
                null
            }
            "notifyMail" -> {
                Notifications.showMail(app, args)
                null
            }
            "notifyShipment" -> {
                Notifications.showShipment(app, args)
                null
            }
            "notifyNews" -> {
                Notifications.showNews(app, args)
                null
            }
            "notifySpaceReminder" -> {
                Notifications.showReminder(app, args)
                null
            }
            "notifyApproval" -> {
                Notifications.showApproval(app, args)
                null
            }
            "clearMailNotifications" -> {
                Notifications.clearMail(app)
                null
            }
            "openUrl" -> {
                Files.openUrl(app, args.getString("url"))
                null
            }
            "openFile" -> {
                Files.open(app, args.getString("path"), args.getString("filename"), args.getString("mimeType"))
                null
            }
            "saveToDownloads" ->
                Files.saveToDownloads(app, args.getString("path"), args.getString("filename"), args.getString("mimeType"))
            "installApk" -> {
                // Never asked for without the updater; R8 drops the installer from the Play build.
                if (BuildConfig.SELF_UPDATE) Files.installApk(app, args.getString("path"))
                null
            }
            "setPrefs" -> {
                val instant = Prefs.backgroundPush(app)
                Prefs.update(app, args)
                // Instant mail switched on or off: UnifiedPush registrations follow, then the service.
                if (Prefs.backgroundPush(app) != instant) Push.refresh(app) else MailWatchService.sync(app)
                activity.get()?.let { window -> window.runOnUiThread { window.applyPrivacy() } }
                null
            }
            "offlineDays" -> Prefs.offlineDays(app).toString()
            "pushChanged" -> {
                Push.changed(app, args.optBoolean("reregister", false))
                null
            }
            "pushStatus" -> Push.status(app).toString()
            "setUnifiedPush" -> {
                val distributor = if (args.isNull("distributor")) null else args.getString("distributor")
                Push.configure(app, args.getBoolean("enabled"), distributor)
                Push.status(app).toString()
            }
            "setSystemBars" -> {
                activity.get()?.setSystemBars(args.getBoolean("dark"), args.getString("background"))
                null
            }
            "requestNotifications" -> {
                activity.get()?.requestNotificationPermission()
                null
            }
            "uiReady" -> {
                activity.get()?.uiReady()
                null
            }
            "watchSettings" -> {
                Notifications.openWatchSettings(app)
                null
            }
            "pictureTextAvailable" -> PictureText.available(app).toString()
            "pictureText" -> PictureText.read(args.getString("path"))
            "confirm" -> {
                val window = activity.get() ?: return "false"
                window.confirm(args.getString("title"), args.getString("message"), args.getString("ok"), args.getString("cancel"))
                    .toString()
            }
            "prmSync" -> {
                Prm.sync(app, args.optJSONObject("snapshot"))
                null
            }
            "prmTake" -> Prm.take(app)
            "prmCallLogAllowed" -> {
                val allowed = Prm.callLogAllowed(app) ?: return null
                if (!allowed && args.optBoolean("request")) {
                    (activity.get()?.requestCallLog() ?: false).toString()
                } else {
                    allowed.toString()
                }
            }
            "prmCallLog" -> Prm.callLog(app, args.getLong("since"))
            "spaceTake" -> Space.take(app)
            "spaceSync" -> {
                Space.sync(app, args.optJSONObject("today"))
                null
            }
            "dictationAvailable" -> Dictation.available(app).toString()
            "dictate" -> Dictation.listen(activity.get(), args.getString("language"))
            "dictateStop" -> {
                Dictation.stop()
                null
            }
            else -> throw IllegalArgumentException("Unknown call $method")
        }
    }
}
