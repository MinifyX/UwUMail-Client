package app.uumail

import android.util.Base64
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import androidx.credentials.CredentialManager
import androidx.credentials.GetCredentialRequest
import androidx.credentials.GetPublicKeyCredentialOption
import androidx.credentials.PublicKeyCredential
import org.json.JSONObject
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference

/**
 * Passkey sign-in with Android Credential Manager.
 *
 * Rust asks through UwuBridge with the server's challenge, rpId and timeout; we run the system
 * WebAuthn sheet on the UI thread, turn the assertion into the JSON shape the server expects, and
 * hand it back synchronously over the bridge (the caller waits on a latch).
 */
object Passkeys {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    private fun bytes(value: String): ByteArray =
        Base64.decode(value.replace('-', '+').replace('_', '/'), Base64.URL_SAFE)

    fun get(args: JSONObject): JSONObject? {
        val activity = UwuBridge.activityOrNull() ?: return error("No window to show the passkey sheet.")
        val challenge = args.optString("challenge", "")
        val rpId = args.optString("rpId", "")
        if (challenge.isEmpty() || rpId.isEmpty()) return error("The server sent no passkey challenge.")

        val result = AtomicReference<JSONObject?>(null)
        val done = CountDownLatch(1)
        activity.runOnUiThread {
            scope.launch {
                try {
                    val request = GetCredentialRequest.Builder()
                        .addCredentialOption(
                            GetPublicKeyCredentialOption(
                                JSONObject()
                                    .put("challenge", challenge)
                                    .put("rpId", rpId)
                                    .put("timeout", args.optLong("timeout", 60000L))
                                    .put("userVerification", "required")
                                    .toString()
                            )
                        )
                        .build()
                    val response = CredentialManager.create(activity).getCredential(activity, request)
                    val credential = response.credential
                    if (credential is PublicKeyCredential) {
                        result.set(toAssertion(credential))
                    } else {
                        result.set(error("No passkey was returned."))
                    }
                } catch (error: Throwable) {
                    result.set(error("The passkey was cancelled or refused: ${error.message ?: "unknown error"}"))
                } finally {
                    done.countDown()
                }
            }
        }
        // The JNI call is synchronous; the WebAuthn sheet runs on the UI thread.
        if (!done.await(180, TimeUnit.SECONDS)) return error("The passkey took too long.")
        return result.get()
    }

    /** The wire shape of PasskeyAssertion on the server: rawId + clientDataJSON + authenticatorData + signature. */
    private fun toAssertion(credential: PublicKeyCredential): JSONObject {
        val response = credential.authenticationResponseJson
        return JSONObject()
            .put("rawId", credential.rawId.toBase64Url())
            .put("clientDataJSON", response.optString("clientDataJSON"))
            .put("authenticatorData", response.optString("authenticatorData"))
            .put("signature", response.optString("signature"))
            .also { out ->
                val handle = response.optString("userHandle", "")
                if (handle.isNotEmpty()) out.put("userHandle", handle)
            }
    }

    private fun ByteArray.toBase64Url(): String =
        Base64.encodeToString(this, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)

    private fun error(message: String): JSONObject = JSONObject().put("error", message)
}
