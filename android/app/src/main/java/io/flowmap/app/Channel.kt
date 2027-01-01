package io.flowmap.app

import android.net.LocalSocket
import android.net.LocalSocketAddress
import android.os.Process
import org.json.JSONObject
import java.io.DataInputStream
import java.io.DataOutputStream
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/** One channel shared by the activity and overlay. Only the worker touches the socket. */
object Channel {
    private val executor = Executors.newSingleThreadScheduledExecutor()
    private var socket: LocalSocket? = null
    private var sequence = 0L
    private data class Session(val profile:String,val fps:Boolean)
    @Volatile private var proposed: Session? = null
    @Volatile private var watching = false
    private var sent: Session? = null
    @Volatile var generation=0L
        private set
    private fun nextPoll() {
        val delay = when {
            proposed == null -> 650L
            status?.optJSONObject("pointer")!=null -> 20L
            else -> 140L
        }
        executor.schedule({ if(watching || socket!=null) sync(); nextPoll() }, delay,TimeUnit.MILLISECONDS)
    }
    @Volatile var status: JSONObject? = null
        private set
    @Volatile var lastActive: JSONObject? = null
        private set
    @Volatile var issue = ""
        private set

    init {
        nextPoll()
    }

    fun show() { watching = true; executor.execute { sync() } }
    fun load(profile: String?, fps:Boolean=false) {
        val session=profile?.let{Session(it,fps)}
        if (session == proposed) return
        proposed = session
        executor.execute { sync() }
    }
    fun stop() {
        proposed = null
        executor.execute { sync(true) }
    }
    private fun connect(): LocalSocket {
        val channel = LocalSocket()
        try {
            channel.connect(LocalSocketAddress("flowmap.v1." + Process.myUid(), LocalSocketAddress.Namespace.ABSTRACT))
            check(channel.peerCredentials.uid in intArrayOf(0, 2000))
            channel.soTimeout = 1500
            return channel
        } catch (error: Exception) {
            channel.close()
            throw error
        }
    }
    private fun sync(stop: Boolean = false) {
        try {
            val client = socket ?: connect().also { socket = it }
            val requested = proposed
            val op = when {
                stop -> "shutdown"
                requested == sent -> "ping"
                requested == null -> "pause"
                else -> "load"
            }
            val request = JSONObject().put("v", 1).put("seq", ++sequence).put("op", op)
            if (op == "load") request.put("profile", JSONObject(requireNotNull(requested).profile)).put("fps",requested.fps)
            val bytes = request.toString().toByteArray()
            DataOutputStream(client.outputStream).apply { writeInt(bytes.size); write(bytes); flush() }
            val reader = DataInputStream(client.inputStream)
            val length = reader.readInt()
            check(length in 1..16384)
            val data = ByteArray(length)
            reader.readFully(data)
            val response = JSONObject(String(data, Charsets.UTF_8))
            check(response.getLong("seq") == sequence)
            if (response.optString("error").isNotEmpty()) {
                issue = response.getString("error")
                if(proposed==requested) proposed = null
                sent = requested
            } else {
                if (op == "load") {issue = "";generation++}
                sent = requested
            }
            if(response.optBoolean("active"))lastActive=response
            status = response
            if (stop) close()
        } catch (_: Exception) {
            if (sent != null) issue = "守护端已断开，请重新检查激活和输入权限"
            close()
        }
    }
    private fun close() {
        runCatching { socket?.close() }
        socket = null
        sent = null
        lastActive = null
        status = null
    }
}
