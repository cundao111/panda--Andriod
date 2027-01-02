package io.flowmap.app

import android.app.*
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.PixelFormat
import android.graphics.Point
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.*
import android.view.WindowManager
import org.json.JSONObject
import java.util.Locale

/** One consent, one projection, one display. Only the capture looper owns images or JNI state. */
@Suppress("DEPRECATION")
class CaptureService : Service() {
    companion object {
        @Volatile var live:CaptureService?=null
            private set
    }
    private val main=Handler(Looper.getMainLooper())
    private val thread=HandlerThread("flow-hud",android.os.Process.THREAD_PRIORITY_BACKGROUND)
    private lateinit var worker:Handler
    private var projection:MediaProjection?=null
    private var display:VirtualDisplay?=null
    private var reader:ImageReader?=null
    private var size=0 to 0
    private var reportedSize:Pair<Int,Int>?=null
    private var density=0
    private var armed=false
    private var started=0L
    private var lastTime=Long.MIN_VALUE
    private var requestedSession=0L
    @Volatile private var launched=false
    @Volatile private var postedRevision=-1L
    private var postedSession=0L
    private var postedEnabled=false
    private var misses=0
    private val stats=HudMetrics()
    private var connectedAt=0L
    private var confirmStarted=false
    private var checkAt=0L
    private var pkg=""
    private var slot=-1
    private var config=""
    private var interval=1500L
    private lateinit var plan:HudPlan
    private var debug=false
    @Volatile private var until=0L
    @Volatile private var ending=false
    @Volatile var info="等待游戏与守护端"
        private set

    override fun onBind(intent:Intent?)=null
    override fun onCreate() {
        super.onCreate()
        thread.start()
        worker=Handler(thread.looper)
    }
    override fun onStartCommand(intent:Intent?,flags:Int,startId:Int):Int {
        if(intent==null || intent.action=="stop" || live!=null) {end();return START_NOT_STICKY}
        runCatching {
            val stop=PendingIntent.getService(this,37,Intent(this,CaptureService::class.java).setAction("stop"),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
            val builder=if(Build.VERSION.SDK_INT>=26) {
                getSystemService(NotificationManager::class.java)!!.createNotificationChannel(
                    NotificationChannel("hud","武器栏识别",NotificationManager.IMPORTANCE_LOW))
                Notification.Builder(this,"hud")
            } else Notification.Builder(this)
            val n=builder.setSmallIcon(R.drawable.ic_flow).setOngoing(true)
                .setContentTitle("流键 · 正在共享屏幕").setContentText("点此停止采集，保留手动映射").setContentIntent(stop).build()
            if(Build.VERSION.SDK_INT>=29) startForeground(37,n,ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION)
            else startForeground(37,n)
            pkg=requireNotNull(intent.getStringExtra("target"))
            val store=Store(this)
            slot=store.slot(pkg)
            val cfg=store.weapons(pkg,slot)
            config=cfg.toString()
            debug=cfg.optJSONObject("debug")?.optBoolean("enabled")==true
            interval=(cfg.optJSONObject("recognition")?.optLong("poll_interval_ms",1500) ?: 1500L).coerceIn(500L,30000L)
            plan=HudPlan(interval,cfg.optJSONObject("recognition")?.optLong("result_ttl_ms",2500L) ?: 2500L)
            val grant=requireNotNull(intent.getParcelableExtra<Intent>("grant"))
            val mp=requireNotNull(getSystemService(MediaProjectionManager::class.java)!!.getMediaProjection(Activity.RESULT_OK,grant))
            projection=mp
            mp.registerCallback(callback,worker)
            live=this
            worker.post {
                guarded {
                    System.loadLibrary("mappingd")
                    val error=Bridge.prepareHud(config,pkg,filesDir.absolutePath)
                    check(error==""){error ?: "无法初始化识别库"}
                }
            }
            main.postDelayed({if(!launched && !ending) end("未进入目标游戏，已停止共享")},35000)
        }.onFailure {end(it.message ?: "共享失败")}
        return START_NOT_STICKY
    }
    private val callback=object:MediaProjection.Callback(){
        override fun onStop(){end()}
        override fun onCapturedContentResize(width:Int,height:Int) {
            if(width>0 && height>0 && !ending) {
                reportedSize=HudBox.scaled(width,height)
                if(size.first>0 && reportedSize!=size) guarded {
                    detach()
                    plan.discardCandidate()
                    schedule(160)
                }
            }
        }
        override fun onCapturedContentVisibilityChanged(isVisible:Boolean) {
            if(!isVisible && until>0) end()
        }
    }
    private inline fun guarded(block:()->Unit){
        if(!ending) runCatching(block).onFailure {end(it.message ?: "识别不可用")}
    }
    fun foreground(target:String,layout:Int,enabled:Boolean){
        if(target!=pkg || slot!=layout){end();return}
        if(enabled) {
            launched=true
            until=SystemClock.elapsedRealtime()+850
        } else if(until!=0L) {
            postedRevision=-1
            until=0
            worker.post {guarded {cancel()}}
        }
    }
    fun allowed()=live===this && !ending && SystemClock.elapsedRealtime()<until

    // Called from Channel's socket executor. Never decode an image on that executor.
    fun status(json:String,s:JSONObject) {
        if(!allowed() || json!=config || !s.optBoolean("active")) return
        val session=s.optLong("session")
        val v=s.optJSONObject("vision")
        val rev=v?.optLong("revision") ?: -2L
        val enabled=s.optBoolean("enabled")
        if(session==postedSession && rev==postedRevision && enabled==postedEnabled)return
        postedSession=session
        postedEnabled=enabled
        postedRevision=rev
        worker.post {
            guarded {
                if(!allowed() || session==0L) {postedRevision=-1;return@guarded}
                if(v==null) {end("请关闭旧守护端并重新激活，检查键位冲突");return@guarded}
                if(!s.optBoolean("enabled")) {cancel();info="映射已暂停";return@guarded}
                if(!v.optBoolean("auto")){
                    if(plan.session!=0L) cancel()
                    info="手动模式 · 点恢复自动继续"
                    if(requestedSession!=session && rev==0L){
                        requestedSession=session
                        Channel.selectWeapon("@start")
                    }
                    return@guarded
                }
                val delay=plan.update(session,rev,v.optLong("wait"),SystemClock.elapsedRealtime()) ?: return@guarded
                detach()
                schedule(delay)
            }
        }
    }
    private fun cancel(){
        detach()
        worker.removeCallbacks(take)
        plan.reset()
    }
    private fun schedule(delay:Long){
        worker.removeCallbacks(take)
        if(plan.session!=0L) worker.postDelayed(take,delay)
    }
    private fun detach(){
        worker.removeCallbacks(timeout)
        worker.removeCallbacks(retryStill)
        if(armed) {
            stats.connectedMs+=SystemClock.elapsedRealtime()-connectedAt
            armed=false
            display?.surface=null
        }
    }
    private fun valid():Boolean{
        if(!allowed()) return false
        val status=Channel.status ?: return false
        val vision=status.optJSONObject("vision") ?: return false
        return status.optLong("session")==plan.session && status.optBoolean("enabled") &&
            vision.optBoolean("auto") && vision.optLong("revision")==plan.revision
    }
    // Static screens may not produce another buffer. Request a single fresh
    // attachment after a bounded wait, never use the previous frame twice.
    private val retryStill=Runnable {guarded {
        if(armed && plan.pending){detach();schedule(10)}
    }}
    private val take=Runnable {guarded {acquire()}}
    private val timeout=Runnable {guarded {
        if(armed){
            detach()
            stats.timeouts++
            if(++misses>=3) end("屏幕未返回有效图像，已停止共享")
            else deliver("",0,0.0,0.0)
        }
    }}
    private fun acquire(){
        if(!valid()) {schedule(300);return}
        if(getSystemService(KeyguardManager::class.java)!!.isKeyguardLocked ||
            !getSystemService(PowerManager::class.java)!!.isInteractive || !usageAllowed()) {end();return}
        val dim=Point()
        (getSystemService(WINDOW_SERVICE) as WindowManager).defaultDisplay.getRealSize(dim)
        val next=reportedSize ?: HudBox.scaled(dim.x,dim.y)
        if(next!=size){
            size=next
            density=(resources.displayMetrics.densityDpi*size.first.toDouble()/dim.x.coerceAtLeast(1)).toInt().coerceAtLeast(1)
            display?.resize(size.first,size.second,density)
            reader?.close()
            lastTime=Long.MIN_VALUE
            reader=ImageReader.newInstance(size.first,size.second,PixelFormat.RGBA_8888,2).also {r->
                r.setOnImageAvailableListener({src->if(src===reader) guarded {receive(src)}},worker)
            }
        }
        val source=requireNotNull(reader)
        source.acquireLatestImage()?.close()
        armed=true
        started=SystemClock.elapsedRealtime()
        connectedAt=started
        if(!plan.pending) checkAt=started
        confirmStarted=plan.pending
        stats.attachments++
        if(display==null) display=requireNotNull(projection?.createVirtualDisplay("FlowMap HUD",size.first,size.second,
            density,DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,source.surface,null,worker))
        else display?.surface=source.surface
        worker.postDelayed(timeout,350)
    }
    private fun receive(src:ImageReader){
        val frame=src.acquireLatestImage() ?: return
        frame.use {image->
            if(!armed) return
            if(!valid()){detach();schedule(300);return}
            if(image.timestamp>0 && image.timestamp<=lastTime) return
            if(image.timestamp>0) lastTime=image.timestamp
            val now=SystemClock.elapsedRealtime()
            // A queued callback can run ahead of an overdue timeout on the same looper.
            if(now-started>=350L){timeout.run();return}
            if(!plan.fresh(now,image.timestamp))return
            misses=0
            val plane=image.planes.first()
            check(plane.pixelStride==4 && plane.buffer.isDirect){"不支持的共享像素格式"}
            val t=System.nanoTime()
            val result=JSONObject(requireNotNull(Bridge.readHud(plane.buffer.slice(),image.width,image.height,plane.rowStride)))
            val elapsed=(System.nanoTime()-t)/1e6
            stats.sample(elapsed)
            deliver(result.getString("id"),result.getInt("slot"),result.getDouble("score"),elapsed,image.timestamp)
        }
    }
    private fun deliver(id:String,position:Int,score:Double,ms:Double,imageNs:Long=0L){
        if(!valid()) {detach();schedule(300);return}
        val accepted=plan.decide(id,position,SystemClock.elapsedRealtime(),imageNs)
        if(accepted==null) {
            if(armed && !confirmStarted) worker.postDelayed(retryStill,90)
            else {detach();schedule(40)}
            return
        }
        detach()
        stats.decision(accepted,SystemClock.elapsedRealtime()-checkAt)

        info=String.format(Locale.ROOT,"%s · 槽 %d · %.3f · %.2f ms\n匹配 %d 帧 · 超时 %d 次",accepted.ifEmpty{"全局"},position,score,ms,stats.frames,stats.timeouts)
        if(debug) android.util.Log.d("FlowMapHUD",info)
        Channel.observe(this,plan.session,plan.revision,accepted,started)
        schedule(interval)
    }
    fun end(reason:String?=null){
        if(ending) return
        ending=true
        main.post {
            if(reason!=null) toast(reason)
            stopSelf()
        }
    }
    override fun onDestroy(){
        ending=true
        if(live===this) {
            live=null
            Channel.selectWeapon("@stop")
        }
        main.removeCallbacksAndMessages(null)
        worker.removeCallbacksAndMessages(null)
        worker.post {
            runCatching {detach()}
            runCatching {display?.release()}
            runCatching {reader?.close()}
            runCatching {projection?.unregisterCallback(callback)}
            runCatching {projection?.stop()}
            runCatching {Bridge.clearHud()}
            if(pkg.isNotBlank() && stats.attachments>0) {
                val report=stats.summary()
                Store(this).prefs.edit().putString("hudStats:$pkg:$slot",report).apply()
                if(debug) android.util.Log.d("FlowMapHUD",report)
            }
            thread.quitSafely()
        }
        super.onDestroy()
    }
}
