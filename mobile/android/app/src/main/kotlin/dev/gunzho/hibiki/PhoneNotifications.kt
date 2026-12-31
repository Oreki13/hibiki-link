package dev.gunzho.hibiki

import android.app.Notification
import android.app.NotificationManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.os.Process
import android.provider.Settings
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

class PhoneNotifications : NotificationListenerService() {
    private val wifi get() = (application as HibikiApplication).wifi
    @Volatile var ready = false
        private set

    override fun onListenerConnected() {
        ready = true
        wifi.listener(this, true)
    }

    override fun onListenerDisconnected() {
        ready = false
        wifi.listener(this, false)
    }

    override fun onDestroy() {
        if (ready) onListenerDisconnected()
        super.onDestroy()
    }

    override fun onNotificationPosted(sbn: StatusBarNotification) = wifi.notification(this, sbn, false)
    override fun onNotificationRemoved(sbn: StatusBarNotification) = wifi.notification(this, sbn, true)

    fun available(): Boolean = ready && granted(this)

    companion object {
        private fun component(context: Context) = ComponentName(context, PhoneNotifications::class.java)

        // The user's grant. It stays true while Android has the listener unbound.
        fun granted(context: Context): Boolean {
            val name = component(context)
            if (Build.VERSION.SDK_INT >= 27)
                return context.getSystemService(NotificationManager::class.java)
                    .isNotificationListenerAccessGranted(name)
            return Settings.Secure.getString(context.contentResolver, "enabled_notification_listeners")
                .orEmpty().split(':').any { ComponentName.unflattenFromString(it) == name }
        }

        // Android ignores requestRebind() unless the listener was unbound on request, and an app
        // can only request that for an unconnected listener since API 34. Do not toggle the
        // component instead: Android 15+ can revoke the grant of a disabled listener.
        // This has no effect while Android still counts an earlier binding as pending.
        fun rebind(context: Context) {
            if (Build.VERSION.SDK_INT < 34) return
            requestUnbind(component(context))
            requestRebind(component(context))
        }
    }
}

private fun uuid() = UUID.randomUUID().toString()
// An older notification still reaches the PC list, without a late popup.
private const val MISSED_MS = 5 * 60_000L
// Edits that stay silent on the PC, such as download progress, do not change it.
private class Alert(val sequence: Long, val postedAt: Long)
// `item` is what the PC gets. `message` never leaves the phone: it tells a new chat message from
// a repost when the text is hidden. Null if there is no incoming message to compare.
private class Row(val item: JSONObject, private val message: Int?) {
    fun same(old: Row) = (message == null || message == old.message) &&
        listOf("title", "body", "chat", "app").all { item.get(it) == old.item.get(it) }
    // The PC alerts for a new row and for an edited chat (popup.rs).
    fun alerts(old: Row?) = old == null || (item.getBoolean("chat") && !same(old))
}
private val sensitive = Regex("""(?i)\b(otp|pin|passcode|password|verification|verifikasi|sandi)\b|(?<!\d)\d{4,8}(?!\d)""")

// All calls run on WifiLink's serial queue. Keep only one peer's active set in RAM.
class NotificationSync(private val app: Context, private val send: (JSONObject) -> Unit) {
    private val prefs = app.getSharedPreferences("notifications.v1", Context.MODE_PRIVATE)
    private val current = mutableMapOf<String, Row>()
    // The latest alert of each notification, until the PC confirms its sequence.
    private val unconfirmed = mutableMapOf<String, Alert>()
    private var desktop: String? = null
    private var epoch = uuid()
    private var sequence = 0L
    private var streaming = false
    private var listener: PhoneNotifications? = null
    private val allowed get() = desktop?.let { prefs.getStringSet(it, emptySet()) }.orEmpty()
    private val content get() = prefs.getBoolean("content.$desktop", false)

    fun status() = mapOf("access" to PhoneNotifications.granted(app),
        "listening" to (listener?.available() == true),
        "allowed" to allowed.toList(), "content" to content)

    fun rebind() {
        if (listener?.available() != true && PhoneNotifications.granted(app)) PhoneNotifications.rebind(app)
    }

    fun apps(): List<Map<String,String>> {
        val intent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
        val packages = app.packageManager.queryIntentActivities(intent, 0)
            .map { it.activityInfo.packageName }.toMutableSet()
        packages.addAll(allowed)
        active().forEach { packages.add(it.packageName) }
        packages.remove(app.packageName)
        return packages.map { mapOf("package" to it,"name" to label(it)) }.sortedBy { it["name"] }
    }

    private fun label(pkg: String) = runCatching {
        val pm = app.packageManager
        pm.getApplicationLabel(pm.getApplicationInfo(pkg, 0)).toString().take(100)
    }.getOrDefault(pkg)

    fun configure(id: String, packages: Set<String>, share: Boolean) {
        require(id == desktop && packages.size <= 512 && app.packageName !in packages)
        prefs.edit().putStringSet(id, packages).putBoolean("content.$id", share).apply()
        reset()
    }

    fun forget(id: String) {
        prefs.edit().remove(id).remove("content.$id").apply()
    }

    fun attach(source: PhoneNotifications, connected: Boolean) {
        if (!connected && listener !== source) return
        listener = if (connected) source else null
        snapshot(known = null)
    }

    fun select(id: String?) {
        streaming = false
        if (desktop != id) {
            desktop = id
            reset()
        }
    }

    private fun reset() {
        epoch = uuid()
        sequence = 0
        current.clear()
        unconfirmed.clear()
        snapshot(known = null)
    }

    // The snapshot holds every active notification, so no separate event needs a resend.
    fun resume(id: String, last: Long) {
        ack(id, last)
        streaming = true
        snapshot()
    }

    fun ack(id: String, last: Long) {
        if (id == epoch && last <= sequence) unconfirmed.values.removeAll { it.sequence <= last }
    }

    private fun active(): List<StatusBarNotification> {
        val source = listener?.takeIf { it.available() } ?: return emptyList()
        return runCatching { source.activeNotifications.orEmpty().filter { it.user == Process.myUserHandle() } }
            .getOrDefault(emptyList())
    }

    // A malformed third-party notification must not bring down the connection.
    private fun record(sbn: StatusBarNotification): Row? = try {
        filtered(sbn)
    } catch (_: RuntimeException) {
        null
    }

    private fun filtered(sbn: StatusBarNotification): Row? {
        val n = sbn.notification
        val pkg = sbn.packageName
        if (sbn.user != Process.myUserHandle() || pkg == app.packageName || pkg !in allowed ||
            n.visibility == Notification.VISIBILITY_SECRET || n.flags and Notification.FLAG_GROUP_SUMMARY != 0 ||
            sbn.key.length > 1024) return null
        val share = content
        // Hidden text only serves to compare, so a notification without readable text still counts.
        val (title, body) = runCatching {
            n.extras.getCharSequence(Notification.EXTRA_TITLE)?.toString().orEmpty() to
                (n.extras.getCharSequence(Notification.EXTRA_BIG_TEXT)
                    ?: n.extras.getCharSequence(Notification.EXTRA_TEXT))?.toString().orEmpty()
        }.getOrElse { if (share) throw it else "" to "" }
        val hidden = !share || sensitive.containsMatchIn("$title $body")
        val chat = n.category == Notification.CATEGORY_MESSAGE
        val item = JSONObject().put("notification_key", sbn.key).put("package", pkg)
            .put("app", label(pkg)).put("chat", chat)
            .put("title", if (hidden) "" else title.take(160))
            .put("body", if (hidden) "Isi disembunyikan" else body.take(800))
            .put("posted_at_ms", sbn.postTime)
        return Row(item, if (chat) latest(sbn, "$title\n$body") else null)
    }

    // Time and text of the last incoming message, or `text` if the app lists no messages. The time
    // tells two equal texts apart. The user's own messages have no sender and do not count.
    @Suppress("DEPRECATION")
    private fun latest(sbn: StatusBarNotification, text: String): Int? {
        try {
            val messages = sbn.notification.extras.getParcelableArray(Notification.EXTRA_MESSAGES)
                .orEmpty().filterIsInstance<Bundle>()
            if (messages.isEmpty()) return text.hashCode()
            val last = messages.lastOrNull { it.containsKey("sender") } ?: return null
            // Android 15+ replaces sensitive messages by one with an empty sender and the time of this
            // read. It keeps `when`, which stays the same if the app reposts the same message.
            val redacted = last.getCharSequence("sender")?.length == 0
            val shown = sbn.notification.`when`
            val time = if (!redacted) last.getLong("time") else if (shown > 0) shown else sbn.postTime
            return "$time\n${last.getCharSequence("text")}".hashCode()
        } catch (_: RuntimeException) {
            return text.hashCode()
        }
    }

    private fun message(type: String) = JSONObject().put("type", "notification.$type")
        .put("epoch", epoch).put("sequence", sequence)

    // Android can list a notification before its change arrives here. It then counts as an alert,
    // unless the earlier rows are unknown.
    private fun snapshot(known: Map<String, Row>? = current.toMap()) {
        current.clear()
        if (allowed.isNotEmpty()) for (sbn in active().sortedByDescending { it.postTime }) {
            if (current.size == 512) break
            val row = record(sbn) ?: continue
            current[sbn.key] = row
            if (known != null && row.alerts(known[sbn.key])) unconfirmed[sbn.key] = Alert(++sequence, sbn.postTime)
        }
        val access = listener?.available() == true
        if (!access) current.clear()
        if (!streaming) return
        // The PC has one popup, so mark only the newest alert it missed.
        val recent = System.currentTimeMillis() - MISSED_MS
        unconfirmed.filter { (key, alert) -> key in current && alert.postedAt >= recent }
            .maxByOrNull { it.value.postedAt }?.let { current.getValue(it.key).item.put("missed", true) }
        val parts = current.values.map { it.item }.chunked(12).ifEmpty { listOf(emptyList()) }
        val id = uuid()
        for ((index, rows) in parts.withIndex()) {
            if (access && listener?.available() != true) return
            send(message("snapshot").put("snapshot_id", id).put("part", index)
                .put("parts", parts.size).put("items", JSONArray(rows))
                .put("access", access).put("enabled", allowed.isNotEmpty()))
        }
    }

    // Also tracks changes while disconnected, so that the next snapshot can mark what the PC missed.
    fun change(source: PhoneNotifications, sbn: StatusBarNotification, removed: Boolean) {
        if (source !== listener || !source.available() || sbn.packageName !in allowed) return
        val row = if (removed) null else record(sbn)
        val old = current[sbn.key]
        if (row == null && old == null) return
        if (row != null && old != null && row.same(old)) return
        if (row != null && old == null && current.size >= 512) return snapshot()
        if (!source.available()) return
        sequence++
        val event = if (row == null) {
            current.remove(sbn.key)
            unconfirmed.remove(sbn.key)
            message("remove").put("notification_key", sbn.key)
        } else {
            if (row.alerts(old)) unconfirmed[sbn.key] = Alert(sequence, sbn.postTime)
            current[sbn.key] = row
            message("upsert").apply { for (key in row.item.keys()) put(key, row.item.get(key)) }
        }
        if (streaming) send(event.put("event_id",uuid()))
    }
}
