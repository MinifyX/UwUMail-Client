package app.uumail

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

    /**
     * The server's PasskeyAssertion is the standard WebAuthn authentication response JSON: it
     * already has `rawId` and a nested `response` with clientDataJSON, authenticatorData and
     * signature. androidx.credentials hands us exactly that as one JSON string.
     */
    private fun toAssertion(credential: PublicKeyCredential): JSONObject =
        JSONObject(credential.authenticationResponseJson)

    private fun error(message: String): JSONObject = JSONObject().put("error", message)
}
