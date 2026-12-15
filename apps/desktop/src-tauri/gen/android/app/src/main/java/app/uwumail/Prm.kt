package app.uwumail

import android.Manifest
import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.provider.CallLog
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.RemoteInput
import androidx.core.content.ContextCompat
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.time.Instant

/**
 * PRM 2 on Android (plan prm-channels §7, §9.3): "Wie war …?" after a meeting with its actions,
 * the "Chat importieren" share target and the call log. The page hands over what it needs
 * (`sync`); what the notification actions collect waits in a file until the page takes it
 * (`take`), so nothing here talks to a server.
 */
object Prm {
    private const val CHANNEL = "prm"
    private const val SNAPSHOT = "prm-snapshot.json"
    private const val QUEUE = "prm-queue.jsonl"
    private const val ALARMS = "prmAlarms"
    private const val IMPORT_ALIAS = "app.uwumail.ImportChat"
    /** Answers older than this stay out of the file; the page reads it whenever it opens. */
    private const val MAX_QUEUE_LINES = 500
    private const val MAX_CALLS = 2000

    const val EXTRA_MEETING = "meeting"
    const val EXTRA_ANSWER = "answer"
    const val KEY_NOTE = "note"

    private val lock = Any()

    /** The page's snapshot (null: PRM off): the meeting alarms and the share target follow it. */
    fun sync(context: Context, snapshot: JSONObject?) {
        val file = File(context.filesDir, SNAPSHOT)
        if (snapshot == null) file.delete() else file.writeText(snapshot.toString())
        schedule(context, snapshot)
        val alias = ComponentName(context, IMPORT_ALIAS)
        val state = if (snapshot?.optBoolean("chatImport") == true) {
            PackageManager.COMPONENT_ENABLED_STATE_ENABLED
        } else {
            PackageManager.COMPONENT_ENABLED_STATE_DISABLED
        }
        context.packageManager.setComponentEnabledSetting(alias, state, PackageManager.DONT_KILL_APP)
    }

    /** After a reboot the alarms are gone: set them again from the last snapshot. */
    fun restore(context: Context) {
        schedule(context, snapshot(context) ?: return)
    }

    private fun snapshot(context: Context): JSONObject? = try {
        JSONObject(File(context.filesDir, SNAPSHOT).readText())
    } catch (error: Exception) {
        null
    }

    private fun alarmIntent(context: Context, meeting: JSONObject?, key: String): PendingIntent {
        val intent = Intent(context, PrmMeetingReceiver::class.java).apply {
            action = "app.uwumail.PRM_MEETING:$key"
            meeting?.let { putExtra(EXTRA_MEETING, it.toString()) }
        }
        return PendingIntent.getBroadcast(context, key.hashCode(), intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
    }

    /** One inexact alarm per meeting (no exact-alarm permission needed; a few minutes late is fine). */
    private fun schedule(context: Context, snapshot: JSONObject?) {
        val alarms = context.getSystemService(AlarmManager::class.java)
        val prefs = context.getSharedPreferences("prm", Context.MODE_PRIVATE)
        prefs.getStringSet(ALARMS, emptySet())!!.forEach { alarms.cancel(alarmIntent(context, null, it)) }
        val keys = mutableSetOf<String>()
        val meetings = snapshot?.optJSONArray("meetings") ?: JSONArray()
        val accountId = snapshot?.optString("accountId").orEmpty()
        for (i in 0 until meetings.length()) {
            val meeting = meetings.getJSONObject(i).put("accountId", accountId)
            val key = meeting.getString("key")
            val at = try {
                Instant.parse(meeting.getString("at")).toEpochMilli()
            } catch (error: Exception) {
                continue
            }
            if (at <= System.currentTimeMillis()) continue
            alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, alarmIntent(context, meeting, key))
            keys.add(key)
        }
        prefs.edit().putStringSet(ALARMS, keys).apply()
    }

    /** "Wie war …?" with War schön, Notiz (typed in the notification), Sprachnotiz, Hat nicht stattgefunden. */
    fun showMeeting(context: Context, meeting: JSONObject) {
        if (Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        val labels = snapshot(context)?.optJSONObject("labels") ?: return
        val manager = context.getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL, Prefs.localized(context).getString(R.string.channel_prm), NotificationManager.IMPORTANCE_DEFAULT),
        )
        val key = meeting.getString("key")
        fun answer(answer: String, code: Int): PendingIntent {
            val intent = Intent(context, PrmActionReceiver::class.java).apply {
                action = "app.uwumail.PRM_ANSWER:$answer:$key"
                putExtra(EXTRA_MEETING, meeting.toString())
                putExtra(EXTRA_ANSWER, answer)
            }
            // Mutable for the typed note: RemoteInput fills the intent in.
            val flags = PendingIntent.FLAG_UPDATE_CURRENT or
                if (answer == "note") PendingIntent.FLAG_MUTABLE else PendingIntent.FLAG_IMMUTABLE
            return PendingIntent.getBroadcast(context, key.hashCode() + code, intent, flags)
        }
        // "Sprachnotiz" opens the capture sheet and counts as "War schön"; a tap on the notification only opens it.
        fun capture(answered: Boolean, code: Int): PendingIntent {
            val intent = Intent(context, MainActivity::class.java).apply {
                action = MainActivity.ACTION_PRM_CAPTURE
                flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP
                putExtra(MainActivity.EXTRA_CONTACT_ID, meeting.getString("contactId"))
                putExtra(MainActivity.EXTRA_TOKEN, Prefs.launchToken(context))
                if (answered) putExtra(EXTRA_MEETING, meeting.toString())
            }
            return PendingIntent.getActivity(context, key.hashCode() + code, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        }
        val input = RemoteInput.Builder(KEY_NOTE).setLabel(labels.optString("notePlaceholder")).build()
        val note = NotificationCompat.Action.Builder(0, labels.optString("note"), answer("note", 2))
            .addRemoteInput(input)
            .setAllowGeneratedReplies(false)
            .build()
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_stat_nyu)
            .setColor(0xFFFF4D8D.toInt())
            .setContentTitle(meeting.optString("heading"))
            .setContentText(meeting.optString("body"))
            .setCategory(NotificationCompat.CATEGORY_REMINDER)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setAutoCancel(true)
            .setContentIntent(capture(false, 5))
            .addAction(0, labels.optString("good"), answer("good", 1))
            .addAction(note)
            .addAction(0, labels.optString("voice"), capture(true, 4))
            .addAction(0, labels.optString("missed"), answer("missed", 3))
            .build()
        NotificationManagerCompat.from(context).notify("prm:$key", 0, notification)
    }

    fun cancelMeeting(context: Context, key: String) {
        NotificationManagerCompat.from(context).cancel("prm:$key", 0)
    }

    /** A meeting answer for the page; "Sprachnotiz" counts as "War schön" too. */
    fun answered(context: Context, meeting: JSONObject, answer: String, note: String?) {
        val result = if (answer == "missed") "missed" else "good"
        append(
            context,
            JSONObject()
                .put("kind", "meeting")
                .put("accountId", meeting.optString("accountId"))
                .put("contactId", meeting.getString("contactId"))
                .put("date", meeting.getString("date"))
                .put("title", meeting.optString("title"))
                .put("fromEntry", meeting.optBoolean("fromEntry"))
                .put("result", result)
                .put("note", note?.take(5000)),
        )
    }

    private fun append(context: Context, item: JSONObject) = synchronized(lock) {
        val file = File(context.filesDir, QUEUE)
        val lines = if (file.exists()) file.readLines().takeLast(MAX_QUEUE_LINES - 1) else emptyList()
        file.writeText((lines + item.toString()).joinToString("\n", postfix = "\n"))
    }

    /** Everything collected since the last call, as a JSON array; the file is emptied. */
    fun take(context: Context): String = synchronized(lock) {
        val file = File(context.filesDir, QUEUE)
        val list = JSONArray()
        if (file.exists()) {
            file.readLines().filter { it.isNotBlank() }.forEach { line ->
                try {
                    list.put(JSONObject(line))
                } catch (error: Exception) {
                    Log.w("UwUMail", "Dropped a broken PRM queue line")
                }
            }
            file.delete()
        }
        list.toString()
    }

    /** Whether the call log may be read: null in builds without it (Google Play). */
    fun callLogAllowed(context: Context): Boolean? {
        if (!BuildConfig.CALL_LOG) return null
        return ContextCompat.checkSelfPermission(context, Manifest.permission.READ_CALL_LOG) == PackageManager.PERMISSION_GRANTED
    }

    /** Answered and placed calls since `since` (ms), oldest first; missed and declined ones aren't contact. */
    fun callLog(context: Context, since: Long): String {
        val list = JSONArray()
        if (callLogAllowed(context) != true) return list.toString()
        val columns = arrayOf(CallLog.Calls.NUMBER, CallLog.Calls.TYPE, CallLog.Calls.DATE, CallLog.Calls.DURATION)
        context.contentResolver.query(
            CallLog.Calls.CONTENT_URI,
            columns,
            "${CallLog.Calls.DATE} > ? AND ${CallLog.Calls.TYPE} IN (?, ?)",
            arrayOf(since.toString(), CallLog.Calls.INCOMING_TYPE.toString(), CallLog.Calls.OUTGOING_TYPE.toString()),
            "${CallLog.Calls.DATE} ASC",
        )?.use { cursor ->
            while (cursor.moveToNext() && list.length() < MAX_CALLS) {
                val number = cursor.getString(0) ?: continue
                if (number.isBlank()) continue
                list.put(
                    JSONObject()
                        .put("number", number)
                        .put("direction", if (cursor.getInt(1) == CallLog.Calls.OUTGOING_TYPE) "out" else "in")
                        .put("startedAt", Instant.ofEpochMilli(cursor.getLong(2)).toString())
                        .put("durationSeconds", cursor.getLong(3)),
                )
            }
        }
        return list.toString()
    }
}

/** The alarm after a meeting: shows "Wie war …?". */
class PrmMeetingReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val meeting = intent.getStringExtra(Prm.EXTRA_MEETING) ?: return
        try {
            Prm.showMeeting(context, JSONObject(meeting))
        } catch (error: Exception) {
            Log.w("UwUMail", "Couldn't show the meeting question", error)
        }
    }
}

/** "War schön", a typed note or "Hat nicht stattgefunden": written down for the page, no window. */
class PrmActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val meeting = JSONObject(intent.getStringExtra(Prm.EXTRA_MEETING) ?: return)
        val answer = intent.getStringExtra(Prm.EXTRA_ANSWER) ?: return
        val note = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(Prm.KEY_NOTE)?.toString()
        Prm.answered(context, meeting, answer, note)
        Prm.cancelMeeting(context, meeting.getString("key"))
    }
}
