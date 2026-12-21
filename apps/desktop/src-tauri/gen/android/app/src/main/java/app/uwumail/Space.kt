package app.uwumail

import android.Manifest
import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.service.quicksettings.TileService
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import android.util.Log
import android.widget.RemoteViews
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/**
 * Space on Android (plan space, phase 4): the "In Space" share target, the Quick Settings tile and
 * the widget. Shared text waits in a file until the page takes it (`take`) and keeps it until the
 * server has it, so nothing here talks to a server and nothing is lost offline.
 */
object Space {
    private const val QUEUE = "space-captures.jsonl"
    private const val TODAY = "space-today.json"
    /** As long as `Space/capture` takes. */
    private const val MAX_TEXT = 100_000
    /** The "In Space" share target (an alias of the window). */
    const val SHARE_ALIAS = "app.uwumail.ShareToSpace"

    private val lock = Any()

    /** Saves shared text for the page. */
    fun save(context: Context, text: String) = synchronized(lock) {
        val trimmed = text.trim().take(MAX_TEXT)
        if (trimmed.isEmpty()) return@synchronized
        File(context.filesDir, QUEUE).appendText(JSONObject().put("text", trimmed).toString() + "\n")
    }

    /** The saved texts as a JSON array, oldest first; the file is emptied. */
    fun take(context: Context): String = synchronized(lock) {
        val file = File(context.filesDir, QUEUE)
        val list = JSONArray()
        if (file.exists()) {
            file.readLines().filter { it.isNotBlank() }.forEach { line ->
                try {
                    list.put(JSONObject(line).getString("text"))
                } catch (error: Exception) {
                    Log.w("UwUMail", "Dropped a broken Space queue line")
                }
            }
            file.delete()
        }
        list.toString()
    }

    /** Today's tasks from the page (`{date, tasks}`; null: no Space), shown by the widget. */
    fun sync(context: Context, today: JSONObject?) {
        val file = File(context.filesDir, TODAY)
        if (today == null) file.delete() else file.writeText(today.toString())
        SpaceWidget.refresh(context)
    }

    /** Today's open tasks; empty when the page's list is from another day, null without Space. */
    fun today(context: Context): List<String>? = try {
        val today = JSONObject(File(context.filesDir, TODAY).readText())
        val tasks = today.getJSONArray("tasks")
        if (today.getString("date") != java.time.LocalDate.now().toString()) {
            emptyList()
        } else {
            (0 until tasks.length()).map { tasks.getString(it) }
        }
    } catch (error: Exception) {
        null
    }

    /** Opens the window at the capture field. No token: it only opens an empty field. */
    fun captureIntent(context: Context): PendingIntent = PendingIntent.getActivity(
        context,
        0x5ace,
        Intent(context, MainActivity::class.java)
            .setAction(MainActivity.ACTION_SPACE_CAPTURE)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
}

/** The Quick Settings tile "Space": opens the capture field. */
class SpaceTileService : TileService() {
    override fun onClick() {
        super.onClick()
        if (Build.VERSION.SDK_INT >= 34) {
            startActivityAndCollapse(Space.captureIntent(this))
        } else {
            @Suppress("DEPRECATION", "StartActivityAndCollapseDeprecated")
            startActivityAndCollapse(
                Intent(this, MainActivity::class.java)
                    .setAction(MainActivity.ACTION_SPACE_CAPTURE)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        }
    }
}

/** The home screen widget: a capture button and today's open tasks. */
class SpaceWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        ids.forEach { manager.updateAppWidget(it, views(context)) }
    }

    companion object {
        fun refresh(context: Context) {
            val manager = AppWidgetManager.getInstance(context)
            val ids = manager.getAppWidgetIds(ComponentName(context, SpaceWidget::class.java))
            if (ids.isNotEmpty()) SpaceWidget().onUpdate(context, manager, ids)
        }

        private fun views(context: Context): RemoteViews {
            val views = RemoteViews(context.packageName, R.layout.widget_space)
            val today = Space.today(context)
            val text = when {
                today == null -> context.getString(R.string.space_widget_setup)
                today.isEmpty() -> context.getString(R.string.space_widget_done)
                else -> today.take(5).joinToString("\n") { "○ $it" }
            }
            views.setTextViewText(R.id.space_today, text)
            views.setOnClickPendingIntent(R.id.space_capture, Space.captureIntent(context))
            context.packageManager.getLaunchIntentForPackage(context.packageName)?.let { open ->
                views.setOnClickPendingIntent(
                    R.id.space_today,
                    PendingIntent.getActivity(context, 0x5acf, open, PendingIntent.FLAG_IMMUTABLE),
                )
            }
            return views
        }
    }
}

/**
 * Dictation into the capture field with Android's on-device recognizer only (Android 12+); where
 * there is none, there is no dictation, so the audio never goes to a server.
 */
object Dictation {
    private var recognizer: SpeechRecognizer? = null
    private val main = Handler(Looper.getMainLooper())

    fun available(context: Context): Boolean =
        Build.VERSION.SDK_INT >= 31 && SpeechRecognizer.isOnDeviceRecognitionAvailable(context)

    /** Listens until `stop` or a pause; the text, or null. Blocks the calling (background) thread. */
    fun listen(window: MainActivity?, language: String): String? {
        if (window == null || Build.VERSION.SDK_INT < 31 || !available(window)) return null
        if (!window.requestPermissionBlocking(Manifest.permission.RECORD_AUDIO)) return null
        var heard: String? = null
        val done = CountDownLatch(1)
        main.post {
            recognizer?.destroy()
            val next = SpeechRecognizer.createOnDeviceSpeechRecognizer(window)
            recognizer = next
            next.setRecognitionListener(object : RecognitionListener {
                override fun onResults(results: Bundle?) {
                    heard = results?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull()
                    finish()
                }

                override fun onError(error: Int) = finish()

                private fun finish() {
                    next.destroy()
                    if (recognizer === next) recognizer = null
                    done.countDown()
                }

                override fun onReadyForSpeech(params: Bundle?) {}
                override fun onBeginningOfSpeech() {}
                override fun onRmsChanged(rmsdB: Float) {}
                override fun onBufferReceived(buffer: ByteArray?) {}
                override fun onEndOfSpeech() {}
                override fun onPartialResults(partialResults: Bundle?) {}
                override fun onEvent(eventType: Int, params: Bundle?) {}
            })
            next.startListening(
                Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
                    .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
                    .putExtra(RecognizerIntent.EXTRA_LANGUAGE, language)
                    .putExtra(RecognizerIntent.EXTRA_PREFER_OFFLINE, true),
            )
        }
        // The recognizer always answers; this only guards against a window that went away.
        done.await(3, TimeUnit.MINUTES)
        return heard?.trim()?.takeIf { it.isNotEmpty() }
    }

    fun stop() {
        main.post { recognizer?.stopListening() }
    }
}
