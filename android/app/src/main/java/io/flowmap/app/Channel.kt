package io.flowmap.app

import android.net.LocalSocket
import android.net.LocalSocketAddress
import android.os.Process
import org.json.JSONObject
import java.io.DataInputStream
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/** One channel shared by the activity and overlay. Only the worker touches the socket. */
object Channel {
    private val executor = Executors.newSingleThreadScheduledExecutor()
    private var socket: LocalSocket? = null
    private var sequence = 0L
    private data class Session(val profile:String,val fps:Boolean,val weapons:String?)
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
    fun load(profile: String?, fps:Boolean=false, weapons:String?=null) {
        val session=profile?.let{Session(it,fps,weapons)}
        if (session == proposed) return
        proposed = session
        executor.execute { sync() }
    }
    // Selection travels on the next ping, never as a new layout request.
    fun selectWeapon(id:String) {
        val target = proposed ?: return
        val session = status?.optLong("session") ?: return
        if (session == 0L) return
        executor.execute {
            if (target === proposed && sent == target && status?.optLong("session")==session) {
                sync(select=id,session=session)
            }
        }
    }
    fun observe(owner:CaptureService,session:Long,rev:Long,id:String,at:Long) {
        val target=proposed ?: return
        executor.execute {
            val age=android.os.SystemClock.elapsedRealtime()-at
            if (owner.allowed() && target===proposed && sent==target && age in 0L..450L &&
                status?.optLong("session")==session && status?.optJSONObject("vision")?.optLong("revision")==rev)
                sync(session=session,observation=JSONObject().put("revision",rev).put("id",id).put("age_ms",age))
        }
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
    private fun sync(stop: Boolean = false,select:String?=null,session:Long=0L,observation:JSONObject?=null) {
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
            if (op == "load" && requested != null) {
                request.put("profile", JSONObject(requested.profile)).put("fps", requested.fps)
                requested.weapons?.let { request.put("weapons", it) }
            }
            if (op == "ping" && select!=null) request.put("select",select).put("session",session)
            if(op=="ping" && observation!=null) request.put("observation",observation).put("session",session)
            val bytes = request.toString().toByteArray()
            val frame = java.nio.ByteBuffer.allocate(4+bytes.size).putInt(bytes.size).put(bytes).array()
            client.outputStream.write(frame)
            val reader = DataInputStream(client.inputStream)
            val length = reader.readInt()
            check(length in 1..16384)
            val data = ByteArray(length)
            reader.readFully(data)
            val response = JSONObject(String(data, Charsets.UTF_8))
            check(response.getLong("seq") == sequence)
            if (response.optString("error").isNotEmpty()) {
                issue = response.getString("error")
                if(op=="load" && proposed==requested) proposed = null
                sent = requested
            } else {
                if (op == "load") {
                    issue = if(requested?.weapons!=null && !response.has("session")) "请关闭旧守护端并重新激活" else response.optString("weapon_issue")
                    generation++
                }
                sent = requested
            }
            if(response.optBoolean("active"))lastActive=response
            status = response
            if(requested===proposed && requested?.weapons!=null)
                CaptureService.live?.status(requested.weapons,response)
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
