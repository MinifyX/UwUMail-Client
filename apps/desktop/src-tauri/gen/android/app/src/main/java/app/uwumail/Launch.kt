package app.uwumail

import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.UUID
import kotlin.concurrent.thread

/** Turns intents (shares, mailto: links, tapped notifications) into UwUMail launch actions. */
object Launch {
    /** Bigger shared files don't fit a mail; copying stops here (the engine applies the same limit). */
    private const val MAX_SHARED_BYTES = 25L * 1024 * 1024

    /** More files than this in one share are left out. */
    private const val MAX_SHARED_FILES = 100

    /** Chat exports for PRM's import may be this big (plan prm-channels §13). */
    private const val MAX_CHAT_EXPORT_BYTES = 50L * 1024 * 1024

    /** `app.uwumail://oauth?…`, where signing in with Microsoft or Google comes back to. */
    private const val OAUTH_SCHEME = "app.uwumail"
    private const val OAUTH_HOST = "oauth"

    /** The "Chat importieren" share target (an alias of the window, switched on with PRM). */
    private const val IMPORT_CHAT = "app.uwumail.ImportChat"

    fun handle(context: Context, intent: Intent?) {
        intent ?: return
        val action = intent.action ?: return
        when {
            action == MainActivity.ACTION_OPEN_MESSAGE -> {
                // Only UwUMail's own notifications carry the token; other apps can't pick a message to show.
                if (intent.getStringExtra(MainActivity.EXTRA_TOKEN) != Prefs.launchToken(context)) return
                val threadId = intent.getStringExtra(MainActivity.EXTRA_THREAD_ID) ?: return
                val messageId = intent.getStringExtra(MainActivity.EXTRA_MESSAGE_ID) ?: return
                report(JSONObject().put("kind", "open").put("threadId", threadId).put("messageId", messageId))
            }
            action == MainActivity.ACTION_OPEN_APPROVAL -> {
                // "Look" or a tap on an approval notification; only UwUMail's own carry the token.
                if (intent.getStringExtra(MainActivity.EXTRA_TOKEN) != Prefs.launchToken(context)) return
                val accountId = intent.getStringExtra(MainActivity.EXTRA_ACCOUNT_ID) ?: return
                val approvalId = intent.getStringExtra(MainActivity.EXTRA_APPROVAL_ID) ?: return
                report(JSONObject().put("kind", "approval").put("accountId", accountId).put("approvalId", approvalId))
            }
            action == MainActivity.ACTION_OPEN_NEWS -> {
                // A tap on a news notification; only UwUMail's own carry the token.
                if (intent.getStringExtra(MainActivity.EXTRA_TOKEN) != Prefs.launchToken(context)) return
                val accountId = intent.getStringExtra(MainActivity.EXTRA_ACCOUNT_ID) ?: return
                val payload = JSONObject().put("kind", "news").put("accountId", accountId)
                intent.getStringExtra(MainActivity.EXTRA_ITEM_ID)?.let { payload.put("itemId", it) }
                intent.getStringExtra(MainActivity.EXTRA_SOURCE_ID)?.let { payload.put("sourceId", it) }
                intent.getStringExtra(MainActivity.EXTRA_COLLECTION_ID)?.let { payload.put("collectionId", it) }
                report(payload)
            }
            action == MainActivity.ACTION_OPEN_SPACE_TASK -> {
                // A tap on a Space reminder; only UwUMail's own carry the token.
                if (intent.getStringExtra(MainActivity.EXTRA_TOKEN) != Prefs.launchToken(context)) return
                val accountId = intent.getStringExtra(MainActivity.EXTRA_ACCOUNT_ID) ?: return
                // With a year: December's year review offer; without a task: the evening review.
                val year = intent.getIntExtra(MainActivity.EXTRA_YEAR, 0)
                if (year > 0) return report(JSONObject().put("kind", "spaceYearReview").put("accountId", accountId).put("year", year))
                val taskId = intent.getStringExtra(MainActivity.EXTRA_TASK_ID)
                    ?: return report(JSONObject().put("kind", "spaceReview").put("accountId", accountId))
                report(JSONObject().put("kind", "space").put("accountId", accountId).put("taskId", taskId))
            }
            // The Space tile or widget: the empty capture field.
            action == MainActivity.ACTION_SPACE_CAPTURE -> report(JSONObject().put("kind", "spaceCapture"))
            action == Intent.ACTION_SEND && intent.component?.className == Space.SHARE_ALIAS -> {
                // "In Space": the capture field with the text, saved only when the person taps it,
                // so another app can't fill Space (or its AI sorting) unseen.
                val text = listOfNotNull(
                    intent.getStringExtra(Intent.EXTRA_SUBJECT),
                    intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString(),
                ).filter { it.isNotBlank() }.distinct().joinToString("\n").trim().take(Space.MAX_TEXT)
                report(JSONObject().put("kind", "spaceCapture").put("text", text))
            }
            action == MainActivity.ACTION_PRM_CAPTURE -> {
                // "Sprachnotiz" or a tap on "Wie war …?"; only UwUMail's own carry the token.
                if (intent.getStringExtra(MainActivity.EXTRA_TOKEN) != Prefs.launchToken(context)) return
                val contactId = intent.getStringExtra(MainActivity.EXTRA_CONTACT_ID) ?: return
                intent.getStringExtra(Prm.EXTRA_MEETING)?.let { meeting ->
                    val parsed = JSONObject(meeting)
                    Prm.answered(context, parsed, "voice", null)
                    Prm.cancelMeeting(context, parsed.getString("key"))
                }
                report(JSONObject().put("kind", "prmCapture").put("contactId", contactId))
            }
            action == Intent.ACTION_SEND && intent.component?.className == IMPORT_CHAT -> {
                // "Chat importieren": one export file for the contacts' channels, not a mail.
                val uri = streams(intent).firstOrNull { sharable(context, it) } ?: return
                val app = context.applicationContext
                thread(name = "uwumail-chat-import") {
                    copy(app, uri, MAX_CHAT_EXPORT_BYTES, MAX_CHAT_EXPORT_BYTES + 1)?.let { file ->
                        report(JSONObject().put("kind", "prmImport").put("file", file))
                    }
                }
            }
            action == Intent.ACTION_VIEW && intent.data?.scheme == OAUTH_SCHEME && intent.data?.host == OAUTH_HOST -> {
                // Only the address counts, no extras. The engine gives it to the sign-in that is waiting,
                // which checks that it belongs to it; any other link is ignored.
                try {
                    UwuNative.call("oauthRedirect", JSONObject().put("url", intent.dataString).toString())
                } catch (error: Exception) {
                    Log.w("UwUMail", "Couldn't hand over the sign-in", error)
                }
            }
            (action == Intent.ACTION_VIEW || action == Intent.ACTION_SENDTO) && intent.data?.scheme == "mailto" ->
                report(JSONObject().put("kind", "mailto").put("url", intent.dataString))
            action == Intent.ACTION_SEND || action == Intent.ACTION_SEND_MULTIPLE -> {
                val uris = streams(intent).filter { sharable(context, it) }
                val subject = intent.getStringExtra(Intent.EXTRA_SUBJECT)
                val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()
                val app = context.applicationContext
                // Copying can take a moment for big videos, so not on the main thread.
                thread(name = "uwumail-share") {
                    val files = JSONArray()
                    // All files together have to fit one mail, so a share can't fill the storage
                    // with copies: once the budget is used up, the rest is only named, not copied.
                    var budget = MAX_SHARED_BYTES
                    uris.take(MAX_SHARED_FILES).forEach { uri ->
                        copy(app, uri, budget)?.let { file ->
                            files.put(file)
                            val size = file.getLong("size")
                            if (size <= budget) budget -= size
                        }
                    }
                    report(JSONObject().put("kind", "share").put("subject", subject).put("text", text).put("files", files))
                }
            }
            else -> return
        }
        // Handled once, not again when Android recreates the window.
        intent.action = Intent.ACTION_MAIN
    }

    private fun report(payload: JSONObject) {
        try {
            UwuNative.call("launch", payload.toString())
        } catch (error: Exception) {
            Log.w("UwUMail", "Couldn't hand over the launch action", error)
        }
    }

    @Suppress("DEPRECATION")
    private fun streams(intent: Intent): List<Uri> = when (intent.action) {
        Intent.ACTION_SEND -> listOfNotNull(intent.getParcelableExtra(Intent.EXTRA_STREAM) as? Uri)
        else -> intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM).orEmpty()
    }

    /**
     * Only files another app offers through a content provider. UwUMail reads shared files with its
     * own rights, so `file://` paths and UwUMail's own provider would let an app attach UwUMail's
     * private data (the mail cache, saved attachments) to a draft.
     */
    private fun sharable(context: Context, uri: Uri): Boolean {
        val authority = uri.authority.orEmpty()
        val ours = authority == context.packageName || authority.startsWith("${context.packageName}.")
        if (uri.scheme != ContentResolver.SCHEME_CONTENT || ours) {
            Log.w("UwUMail", "Ignored a shared file that isn't offered by another app")
            return false
        }
        return true
    }

    /**
     * Copies a shared file into the cache, where the engine can read it, as long as it fits the
     * `limit` left for this share. A file that doesn't is reported as too big, without its bytes.
     */
    private fun copy(context: Context, uri: Uri, limit: Long, tooBig: Long = MAX_SHARED_BYTES + 1): JSONObject? {
        val folder = File(context.cacheDir, "shared/${UUID.randomUUID()}")
        return try {
            val resolver = context.contentResolver
            var name = uri.lastPathSegment ?: "attachment"
            resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
                if (cursor.moveToFirst() && !cursor.isNull(0)) name = cursor.getString(0)
            }
            folder.mkdirs()
            val target = File(folder, Files.safeName(name))
            var size = 0L
            resolver.openInputStream(uri).use { input ->
                requireNotNull(input) { "Nothing to read" }
                target.outputStream().use { output ->
                    val buffer = ByteArray(64 * 1024)
                    while (size <= limit) {
                        val read = input.read(buffer)
                        if (read < 0) break
                        output.write(buffer, 0, read)
                        size += read
                    }
                }
            }
            // Too big: keep the name for the "left out" hint, not the bytes.
            if (size > limit) {
                target.writeBytes(ByteArray(0))
                size = tooBig
            }
            JSONObject()
                .put("path", target.absolutePath)
                .put("filename", target.name)
                .put("mimeType", resolver.getType(uri) ?: "application/octet-stream")
                .put("size", size)
        } catch (error: Exception) {
            Log.w("UwUMail", "Couldn't read a shared file", error)
            folder.deleteRecursively()
            null
        }
    }
}
