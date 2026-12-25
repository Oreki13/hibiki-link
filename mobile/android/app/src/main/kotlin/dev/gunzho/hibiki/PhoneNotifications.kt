package dev.gunzho.hibiki

import android.app.Notification
import android.app.NotificationManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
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
private val sensitive = Regex("""(?i)\b(otp|pin|passcode|password|verification|verifikasi|sandi)\b|(?<!\d)\d{4,8}(?!\d)""")

// All calls run on WifiLink's serial queue. Keep only one peer's active set in RAM.
class NotificationSync(private val app: Context, private val send: (JSONObject) -> Unit) {
    private val prefs = app.getSharedPreferences("notifications.v1", Context.MODE_PRIVATE)
    private val current = mutableMapOf<String, JSONObject>()
    private val pending = ArrayDeque<JSONObject>()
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
        reset()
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
        pending.clear()
        if (streaming) snapshot()
    }

    fun resume(id: String, last: Long) {
        streaming = true
        if (epoch == id && listener?.available() == true &&
            pending.firstOrNull()?.optLong("sequence") == last + 1) {
            for (event in pending) {
                if (listener?.available() != true) break
                send(event.put("historical", true))
            }
        }
        snapshot()
    }

    fun ack(id: String, last: Long) {
        if (id != epoch || last > sequence) return
        while (pending.isNotEmpty() && pending.first().getLong("sequence") <= last) pending.removeFirst()
    }

    private fun active(): List<StatusBarNotification> {
        val source = listener?.takeIf { it.available() } ?: return emptyList()
        return runCatching { source.activeNotifications.orEmpty().filter { it.user == Process.myUserHandle() } }
            .getOrDefault(emptyList())
    }

    // A malformed third-party notification must not bring down the connection.
    private fun record(sbn: StatusBarNotification): JSONObject? = try {
        filtered(sbn)
    } catch (_: RuntimeException) {
        null
    }

    private fun filtered(sbn: StatusBarNotification): JSONObject? {
        val n = sbn.notification
        val pkg = sbn.packageName
        if (sbn.user != Process.myUserHandle() || pkg == app.packageName || pkg !in allowed ||
            n.visibility == Notification.VISIBILITY_SECRET || n.flags and Notification.FLAG_GROUP_SUMMARY != 0 ||
            sbn.key.length > 1024) return null
        val share = content
        val title = if (share) n.extras.getCharSequence(Notification.EXTRA_TITLE)?.toString().orEmpty() else ""
        val body = if (share) (n.extras.getCharSequence(Notification.EXTRA_BIG_TEXT)
            ?: n.extras.getCharSequence(Notification.EXTRA_TEXT))?.toString().orEmpty() else ""
        val hidden = !share || sensitive.containsMatchIn("$title $body")
        return JSONObject().put("notification_key", sbn.key).put("package", pkg)
            .put("app", label(pkg)).put("chat", n.category == Notification.CATEGORY_MESSAGE)
            .put("title", if (hidden) "" else title.take(160))
            .put("body", if (hidden) "Isi disembunyikan" else body.take(800))
            .put("posted_at_ms", sbn.postTime)
    }

    private fun message(type: String) = JSONObject().put("type", "notification.$type")
        .put("epoch", epoch).put("sequence", sequence)

    private fun snapshot() {
        current.clear()
        if (allowed.isNotEmpty()) for (sbn in active().sortedByDescending { it.postTime }) {
            if (current.size == 512) break
            record(sbn)?.let { current[sbn.key] = it }
        }
        val access = listener?.available() == true
        if (!access) current.clear()
        val parts = current.values.chunked(12).ifEmpty { listOf(emptyList()) }
        val id = uuid()
        for ((index, rows) in parts.withIndex()) {
            if (access && listener?.available() != true) return
            send(message("snapshot").put("snapshot_id", id).put("part", index)
                .put("parts", parts.size).put("items", JSONArray(rows))
                .put("access", access).put("enabled", allowed.isNotEmpty()))
        }
    }

    fun change(source: PhoneNotifications, sbn: StatusBarNotification, removed: Boolean) {
        if (!streaming || source !== listener || !source.available() || sbn.packageName !in allowed) return
        val item = if (removed) null else record(sbn)
        val old = current[sbn.key]
        if (item == null && old == null) return
        if (item != null && old != null && listOf("title","body","chat","app")
                .all { item.get(it) == old.get(it) }) return
        if (item != null && old == null && current.size >= 512) return snapshot()
        if (!source.available()) return
        sequence++
        val event = if (item == null) {
            current.remove(sbn.key)
            message("remove").put("notification_key", sbn.key)
        } else {
            current[sbn.key] = item
            message("upsert").apply { for (key in item.keys()) put(key, item.get(key)) }
        }
        event.put("event_id",uuid())
        if (pending.size == 128) pending.removeFirst()
        pending.addLast(event)
        send(event)
    }
}
