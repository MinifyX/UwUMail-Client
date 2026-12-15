package app.uwumail

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** Reconnects for new mail after a reboot or an update, without opening a window. */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.action) {
            Intent.ACTION_BOOT_COMPLETED, Intent.ACTION_MY_PACKAGE_REPLACED -> {
                MailWatchService.start(context)
                // Tells the distributor about UwUMail's accounts again and renews their subscriptions.
                Push.refresh(context)
                // Alarms don't survive a reboot: the "Wie war …?" questions come back from the last snapshot.
                Prm.restore(context)
            }
        }
    }
}
