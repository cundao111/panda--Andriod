package io.flowmap.app

import android.app.*
import android.app.usage.UsageEvents
import android.app.usage.UsageStatsManager
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.Point
import android.os.*
import android.provider.Settings
import android.view.*
import android.widget.*
import org.json.JSONObject
import org.json.JSONArray
import kotlin.math.abs
import kotlin.math.max

@Suppress("DEPRECATION")
class OverlayService : Service() {
    private lateinit var store: Store
    private lateinit var wm: WindowManager
    private val handler = Handler(Looper.getMainLooper())
    private var pkg = ""
    private var foreground = ""
    private var seen = 0L
    private var visible = false
    private var paused = false
    private var typing = false
    private var draft: JSONObject? = null
    private var layer: FrameLayout? = null
    private var ball: TextView? = null
    private var selector: View? = null
    private var weaponConfig: JSONObject? = null
    private var lastWeaponIssue=""
    private var lastState = ""
    private var useMarker = true
    private var opacity = 65
    private var size = 46
    private var style=0
    private var hue=0
    private var reticleSize=26
    private var hidden=false
    private var showStats=false
    private var shown:TextView?=null
    private var pointer:PointerShape?=null
    private var generation=-1L
    private var hidePresses=0
    private var cyclePresses=0
    private val colors=intArrayOf(Color.rgb(105,255,206),Color.WHITE,Color.RED,Color.YELLOW,Color.CYAN,Color.MAGENTA)
    private val styles=listOf("十字","圆点","圈点","分离十字","圆环十字")
    private fun trackPointer(v:PointerShape){
        val hx=store.prefs.getFloat("hx",.12f)
        val hy=store.prefs.getFloat("hy",.08f)
        v.post(object:Runnable{
            override fun run(){
                if(v!==pointer || !visible || draft!=null)return
                val s=Channel.status
                val pos=s?.optJSONObject("pointer")
                v.visibility=if(pos!=null)View.VISIBLE else View.INVISIBLE
                if(pos!=null){
                    v.translationX=pos.optDouble("x").toFloat()*dimensions.x-v.width*hx
                    v.translationY=pos.optDouble("y").toFloat()*dimensions.y-v.height*hy
                }
                v.postOnAnimation(this)
            }
        })
    }
    private var lastChange = 0L
    private val dimensions = Point()

    override fun onBind(intent: Intent?) = null
    override fun onCreate() {
        super.onCreate()
        setTheme(android.R.style.Theme_Material_Light_NoActionBar)
        store = Store(this)
        wm = getSystemService(WINDOW_SERVICE) as WindowManager
        val notifications = getSystemService(NOTIFICATION_SERVICE) as NotificationManager
        if (Build.VERSION.SDK_INT >= 26) notifications.createNotificationChannel(
            NotificationChannel("mapping", "映射服务", NotificationManager.IMPORTANCE_LOW))
        val stop = PendingIntent.getService(this, 3, Intent(this, OverlayService::class.java).setAction("stop"),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val builder = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(this, "mapping") else Notification.Builder(this)
        startForeground(12, builder.setSmallIcon(R.drawable.ic_flow).setContentTitle("流键 · 映射会话")
            .setContentText("轻触浮球编辑，长按暂停。点此通知立即停止。")
            .setOngoing(true).setContentIntent(stop).build())
    }
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == "stop") { stopSelf(); return START_NOT_STICKY }
        hide()
        pkg = intent?.getStringExtra("target").orEmpty()
        if (pkg.isBlank()) { stopSelf(); return START_NOT_STICKY }
        paused = false
        foreground = ""
        seen = System.currentTimeMillis() - 5000
        lastChange = SystemClock.elapsedRealtime()
        handler.removeCallbacks(watch)
        handler.post(watch)
        return START_NOT_STICKY
    }
    private fun current(): String {
        if (CanvasActivity.visible) return packageName
        if (!usageAllowed()) return ""
        val now = System.currentTimeMillis()
        val events = (getSystemService(USAGE_STATS_SERVICE) as UsageStatsManager).queryEvents(seen, now)
        val event = UsageEvents.Event()
        while (events.getNextEvent(event)) {
            if (event.eventType == UsageEvents.Event.MOVE_TO_FOREGROUND) foreground = event.packageName
            if (event.eventType == UsageEvents.Event.MOVE_TO_BACKGROUND && event.packageName == foreground) foreground = ""
        }
        seen = now
        return foreground.takeUnless { it == packageName }.orEmpty()
    }
    private val watch = object : Runnable {
        override fun run() {
            if (!Settings.canDrawOverlays(this@OverlayService)) { stopSelf(); return }
            val top = runCatching { current() }.getOrDefault("")
            if (top != pkg && top in store.games) {
                hide()
                pkg = top
            }
            val unlocked = !(getSystemService(KEYGUARD_SERVICE) as KeyguardManager).isKeyguardLocked &&
                (getSystemService(POWER_SERVICE) as PowerManager).isInteractive
            if (top == pkg && unlocked) {
                lastChange = SystemClock.elapsedRealtime()
                if (!visible) {
                    runCatching { showSession() }.onFailure { toast("悬浮窗初始化失败"); stopSelf(); return }
                }
                CaptureService.live?.foreground(pkg,store.slot(pkg),!paused && !typing && draft==null)
                if (draft == null) {
                    val s = Channel.status
                    shown?.text=telemetry()
                    val issue=if(weaponConfig!=null && s?.optBoolean("active")==true) {
                        if(!s.has("session")) "请先关闭旧守护端并重新激活" else s.optString("weapon_issue")
                    }else ""
                    if(issue.isNotBlank() && issue!=lastWeaponIssue)toast(issue)
                    lastWeaponIssue=issue
                    if(s?.optBoolean("active")==true){
                        if(generation!=Channel.generation){generation=Channel.generation;hidePresses=0;cyclePresses=0}
                        val cycles=s.optInt("cycle")
                        if(cycles>cyclePresses){
                            cyclePresses=cycles
                            store.switch(pkg);channel();toast(store.name(pkg))
                        }
                        val presses=s.optInt("hide")
                        if(presses>hidePresses){
                            if((presses-hidePresses)%2!=0)hidden=!hidden
                            hidePresses=presses;render(false)
                        }
                    }
                    val state = when {
                        paused -> "暂停"
                        typing -> "输入"
                        s == null -> "离线"
                        !s.optBoolean("active") -> "待命"
                        !s.optBoolean("enabled") -> "F10"
                        s.optInt("devices") == 0 -> "外设"
                        s.optBoolean("locked") -> "视角"
                        else -> "流键"
                    }
                    if (lastState != state) {
                        lastState = state
                        render(false)
                    }
                    val w=s?.optJSONObject("weapon")
                    if(selector!=null && (w==null || s?.optBoolean("enabled")!=true)){
                        remove(selector);selector=null
                    }
                    val caption=if(w!=null && weaponConfig!=null && (state=="流键" || state=="视角")){
                        val name=w.optString("name").take(6)
                        name+"\n"+if(w.optBoolean("ads"))"开镜" else state
                    }else state
                    if(ball?.text?.toString()!=caption)ball?.text=caption
                }
            } else {
                if (visible) { CaptureService.live?.end(); hide() }
                if (SystemClock.elapsedRealtime() - lastChange > 60000) { stopSelf(); return }
            }
            handler.postDelayed(this, 300)
        }
    }
    private fun params(edit: Boolean, small: Boolean = false): WindowManager.LayoutParams {
        val type = if (Build.VERSION.SDK_INT >= 26) WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY else WindowManager.LayoutParams.TYPE_PHONE
        val bound = if (small) dp(50) else -1
        val flags = if (small) WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
            else WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or (if (edit) 0 else
                WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE)
        return WindowManager.LayoutParams(bound, bound, type, flags, PixelFormat.TRANSLUCENT).apply {
            gravity = Gravity.TOP or Gravity.START
            if (!edit && !small) alpha = 0.72f
            if (Build.VERSION.SDK_INT >= 30 && !small) layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
        }
    }
    private fun showSession() {
        visible = true
        wm.defaultDisplay.getRealSize(dimensions)
        style=store.prefs.getInt("style:$pkg",0)
        hue=store.prefs.getInt("hue:$pkg",0)
        reticleSize=store.prefs.getInt("reticleSize:$pkg",26)
        hidden=store.prefs.getBoolean("hidden:$pkg",false)
        showStats=store.prefs.getBoolean("stats:$pkg",false)
        useMarker = store.prefs.getBoolean("marker:$pkg", true)
        opacity = store.prefs.getInt("opacity:$pkg", 65)
        size = store.prefs.getInt("size:$pkg", 46)
        channel()
        render(false)
        addBall()
    }
    private fun channel() {
        remove(selector); selector=null
        CaptureService.live?.foreground(pkg,store.slot(pkg),visible && !paused && !typing && draft==null)
        if (!visible || paused || typing || draft != null) { Channel.load(null); return }
        weaponConfig=store.weapons(pkg).takeIf { it.optBoolean("enabled") }
        val profile = store.read(pkg).put("width", dimensions.x).put("height", dimensions.y)
        val config=profile.optJSONObject("tuning")?:JSONObject().also{profile.put("tuning",it)}
        val pads=JSONArray()
        for((key,value)in store.prefs.all)if(key.startsWith("controller:")&&value is String&&pads.length()<16)pads.put(JSONObject(value))
        if(pads.length()>0)config.put("calibrations",pads)
        Channel.load(profile.toString(),showStats && pkg!=packageName,weaponConfig?.toString())
    }
    private fun remove(view: View?) { if (view != null) runCatching { wm.removeViewImmediate(view) } }
    private fun hide() {
        visible = false
        remove(selector);selector=null;weaponConfig=null
        typing = false
        pointer=null;shown=null
        draft = null
        lastState = ""
        Channel.load(null)
        remove(layer); layer = null
        remove(ball); ball = null
    }
    override fun onDestroy() { CaptureService.live?.end(); handler.removeCallbacksAndMessages(null); hide(); super.onDestroy() }
    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        hide()
    }
    private fun enterEditor(){
        draft=store.read(pkg)
        channel()
        remove(ball);ball=null
        render(true)
    }
    private fun quickSelect(config:JSONObject,pos:WindowManager.LayoutParams){
        fun close(){remove(selector);selector=null}
        if(selector!=null){close();return}
        val box=stack().apply{background=round(Color.WHITE);setPadding(dp(12),dp(8),dp(12),dp(12))}
        val w=Channel.status?.optJSONObject("weapon")
        box.row(label("切换配置",16,ink,true),btn("关闭"){close()})
        fun choose(id:String){Channel.selectWeapon(id);close()}
        CaptureService.live?.let { service->
            box.item(label(service.info,13,muted))
            box.row(btn("恢复自动",true){choose("@auto")},btn("结束采集"){close();service.end()})
        }
        box.item(btn("恢复全局",w?.optString("id")==""){choose("")})
        for(gun in Weapons.list(config).filter{it.optBoolean("enabled")}){
            val id=gun.getString("id")
            val key=gun.optInt("manual_key")
            val title=gun.getString("name")+(if(key==0)"" else "  ·  "+Weapons.keyName(key))
            box.item(btn(title,id==w?.optString("id")){choose(id)})
        }
        box.item(btn("编辑键位"){close();enterEditor()})
        val menu=ScrollView(this).apply{addView(box);background=round(Color.WHITE)}
        // This compact window never takes focus and never pauses the mapping session.
        val p=params(false,true).apply{
            width=minOf(dp(244),dimensions.x-dp(20))
            height=minOf(dp(420),dimensions.y-dp(50),dp(34+box.childCount*53))
            x=if(pos.x+pos.width+width<dimensions.x)pos.x+pos.width else (pos.x-width).coerceAtLeast(0)
            y=pos.y.coerceIn(0,(dimensions.y-height).coerceAtLeast(0))
        }
        runCatching{wm.addView(menu,p);selector=menu}.onFailure{toast("无法显示枪械菜单")}
    }
    private fun addBall() {
        val p = params(false, true)
        p.x = store.prefs.getInt("x", dp(8)).coerceIn(0, max(0, dimensions.x-p.width))
        p.y = store.prefs.getInt("y", dp(120)).coerceIn(0, max(0, dimensions.y-p.height))
        val handle = label(lastState.ifBlank { "流键" }, 12, Color.WHITE, true).apply {
            background = round(sea, 28)
            setPadding(0,0,0,0)
            maxLines=2
            ellipsize=android.text.TextUtils.TruncateAt.END
            gravity = Gravity.CENTER
            setOnClickListener {
                val config=weaponConfig
                if(config!=null && !paused && !typing && Channel.status?.optBoolean("enabled")==true
                    && Channel.status?.optJSONObject("weapon")!=null) quickSelect(config,p)
                else enterEditor()
            }
            setOnLongClickListener { paused = !paused; channel(); true }
        }
        var x = 0f; var y = 0f; var dx = 0; var dy = 0; var moving = false
        handle.setOnTouchListener { _, e ->
            when (e.actionMasked) {
                MotionEvent.ACTION_DOWN -> { x=e.rawX; y=e.rawY; dx=p.x; dy=p.y; moving=false }
                MotionEvent.ACTION_MOVE -> {
                    if (abs(x-e.rawX)+abs(y-e.rawY) > dp(6)) moving=true
                    if (moving) {
                        handle.cancelLongPress()
                        p.x=(dx+e.rawX-x).toInt().coerceIn(0, max(0, dimensions.x-p.width))
                        p.y=(dy+e.rawY-y).toInt().coerceIn(0, max(0, dimensions.y-p.height))
                        wm.updateViewLayout(handle,p)
                    }
                }
                MotionEvent.ACTION_UP -> if (moving) {
                    if (e.rawY>dimensions.y-dp(90)) {
                        paused=!paused;channel()
                        p.x=dx;p.y=dy;wm.updateViewLayout(handle,p)
                        toast(if(paused)"映射已暂停" else "映射已恢复")
                    }
                    store.prefs.edit().putInt("x", p.x).putInt("y", p.y).apply()
                    handle.isPressed = false
                }
            }
            moving
        }
        wm.addView(handle, p)
        ball = handle
    }

    private fun render(edit: Boolean) {
        remove(layer)
        val screen = FrameLayout(this)
        layer = screen
        pointer=null;shown=null
        if (edit) screen.setBackgroundColor(0x42081620)
        if (useMarker && !paused && (edit || lastState == "视角")) {
            screen.addView(Reticle(this,style,colors[hue]),FrameLayout.LayoutParams(dp(reticleSize),dp(reticleSize),Gravity.CENTER))
        }
        val profile = draft ?: store.read(pkg)
        if(edit){
            val paint=android.graphics.Paint().apply{color=0x66ffffff;strokeWidth=1f}
            val guides=object:View(this){
                override fun onDraw(c:android.graphics.Canvas){
                    for(i in 1..3){
                        c.drawLine(width*i/4f,0f,width*i/4f,height.toFloat(),paint)
                        c.drawLine(0f,height*i/4f,width.toFloat(),height*i/4f,paint)
                    }
                }
            }
            screen.addView(guides,FrameLayout.LayoutParams(-1,-1))
        }
        val keys = profile.getJSONArray("bindings")
        if (edit || (!typing && !hidden && !paused && opacity > 0 && lastState != "F10")) {
            for (i in 0 until keys.length()) marker(screen, keys.getJSONObject(i), i, edit)
        }
        if (edit) toolbar(screen)
        else if(!paused){
            if(showStats){
                val hud=label(telemetry(),11,Color.WHITE,true).apply{background=round(ink,8)}
                shown=hud
                screen.addView(hud,FrameLayout.LayoutParams(-2,-2,Gravity.TOP or Gravity.CENTER_HORIZONTAL).apply{topMargin=dp(28)})
            }
            val tuning=profile.optJSONObject("tuning")
            if(tuning?.optBoolean("cursor")==true || tuning?.optBoolean("stick_cursor")==true){
                val v=PointerShape(this,readCursor())
                val d=dp(store.prefs.getInt("pointerSize",32))
                screen.addView(v,FrameLayout.LayoutParams(d,d))
                pointer=v;trackPointer(v)
            }
        }
        if(!edit && Build.VERSION.SDK_INT>=30){
            screen.setOnApplyWindowInsetsListener { view, insets ->
                val shownIme=insets.isVisible(WindowInsets.Type.ime())
                if(view===layer && visible && draft==null && shownIme!=typing){
                    typing=shownIme
                    channel()
                }
                insets
            }
        }
        wm.addView(screen, params(edit))
    }
    private fun marker(screen: FrameLayout, b: JSONObject, i: Int, edit: Boolean) {
        val at = b.getJSONObject("at")
        val side = dp(size)
        val p = FrameLayout.LayoutParams(side,side)
        p.leftMargin=(at.getDouble("x")*dimensions.x).toInt()-side/2
        p.topMargin=(at.getDouble("y")*dimensions.y).toInt()-side/2
        val mark = label(Layouts.title(b)+"\n"+b.getInt("key"), 10, Color.WHITE, true).apply {
            gravity = Gravity.CENTER
            setPadding(0,0,0,0)
            background = round(ink, size).apply { setStroke(dp(1), mint) }
            alpha = if (edit) 1f else opacity/100f
        }
        screen.addView(mark,p)
        if (!edit) return
        var moved = false
        var startX = 0f; var startY = 0f
        mark.setOnTouchListener { _, e ->
            when(e.actionMasked) {
                MotionEvent.ACTION_DOWN -> { moved=false; startX=e.rawX; startY=e.rawY }
                MotionEvent.ACTION_MOVE -> {
                    if (abs(startX-e.rawX)+abs(startY-e.rawY)>dp(4)) moved=true
                    if (moved) {
                        val x=(e.rawX/dimensions.x).coerceIn(0f,1f)
                        val y=(e.rawY/dimensions.y).coerceIn(0f,1f)
                        val oldX=at.getDouble("x")
                        val oldY=at.getDouble("y")
                        at.put("x", x.toDouble()).put("y", y.toDouble())
                        b.optJSONObject("params")?.optJSONArray("bounds")?.let{bounds->
                            for(n in 0..3){
                                val delta=if(n%2==0)x-oldX else y-oldY
                                bounds.put(n,(bounds.getDouble(n)+delta).coerceIn(0.0,1.0))
                            }
                        }
                        val points=b.getJSONObject("action").optJSONArray("points")
                        if(points!=null)for(n in 0 until points.length()){
                            val q=points.getJSONObject(n)
                            q.put("x",(q.getDouble("x")+x-oldX).coerceIn(0.0,1.0)).put("y",(q.getDouble("y")+y-oldY).coerceIn(0.0,1.0))
                        }
                        val steps=b.getJSONObject("action").optJSONArray("steps")
                        if (steps!=null) for (n in 0 until steps.length()) {
                            val step=steps.getJSONObject(n)
                            for (field in listOf("at","to","other")) {
                                val pt=step.optJSONObject(field) ?: continue
                                if (pt !== at) pt.put("x",(pt.getDouble("x")+x-oldX).coerceIn(0.0,1.0))
                                    .put("y",(pt.getDouble("y")+y-oldY).coerceIn(0.0,1.0))
                            }
                        }
                        p.leftMargin=(x*dimensions.x).toInt()-side/2
                        p.topMargin=(y*dimensions.y).toInt()-side/2
                        mark.layoutParams=p
                    }
                }
                MotionEvent.ACTION_UP -> if (!moved) editKey(screen,i,b)
            }
            true
        }
    }
    private fun toolbar(screen: FrameLayout) {
        val strip = LinearLayout(this).apply { background=round(Color.WHITE); setPadding(dp(6),dp(5),dp(6),dp(5)) }
        fun add(title:String, f:()->Unit) {
            strip.addView(btn(title,false,f),LinearLayout.LayoutParams(-2,-2).apply { marginEnd=dp(4) })
        }
        add("保存") {
            runCatching {
                store.save(pkg, requireNotNull(draft))
                store.prefs.edit().putBoolean("marker:$pkg",useMarker).putInt("size:$pkg",size).putInt("opacity:$pkg",opacity)
                    .putInt("style:$pkg",style).putInt("hue:$pkg",hue).putInt("reticleSize:$pkg",reticleSize)
                    .putBoolean("hidden:$pkg",hidden).putBoolean("stats:$pkg",showStats).apply()
                hide();showSession()
            }.onFailure { toast(it.message ?: "保存失败") }
        }
        add("取消") { hide();showSession() }
        add("＋ 键位") {
            val box=panel(screen)
            box.item(label("选择动作",18,ink,true))
            val keys=requireNotNull(draft).getJSONArray("bindings")
            val taken=(0 until keys.length()).map{keys.getJSONObject(it).getInt("key")}
            fun button(i:Int)=btn(Layouts.titles[i]){
                val kind=Layouts.kinds[i]
                val code=when(kind){"pad"->17;"sight"->41;"fire"->272;"hero"->273;"stick"->304;else-> (16..200).first{it!=68 && it !in taken}}
                editKey(screen,-1,Layouts.binding(kind,code,.5,.5))
            }
            for(i in Layouts.kinds.indices step 2){
                if(i+1<Layouts.kinds.size)box.row(button(i),button(i+1)) else box.item(button(i))
            }
            box.item(btn("返回"){render(true)})
        }
        add("手绘轨迹"){recordPath(screen,false)}
        add("顺序点选"){recordPath(screen,true)}
        add("快捷设置"){shortcuts(screen)}
        add("显示") {
            val box=panel(screen)
            slider(box,"透明度",0,100,opacity){opacity=it}
            slider(box,"标记尺寸",30,82,size){size=it}
            slider(box,"准星大小",8,72,reticleSize){reticleSize=it}
            box.row(btn(styles[style]){style=(style+1)%styles.size;render(true)},btn("切换颜色"){hue=(hue+1)%colors.size;render(true)})
            box.item(CheckBox(this).apply{text="游戏时隐藏键位";isChecked=hidden;setOnCheckedChangeListener{_,v->hidden=v}})
            box.item(CheckBox(this).apply{text="显示游戏 FPS、电池、网络和输入统计";isChecked=showStats;setOnCheckedChangeListener{_,v->showStats=v}})
            box.item(btn("准星 · "+if(useMarker)"开启" else "关闭") { useMarker=!useMarker;render(true) })
            box.item(btn("返回",true){render(true)})
        }
        add("切换 · ${store.name(pkg)}") {
            val box=panel(screen)
            box.item(label("切换将放弃未保存的编辑",16,ink,true))
            for(id in store.slots(pkg))box.item(btn(store.name(pkg,id),id==store.slot(pkg)){store.select(pkg,id);hide();showSession()})
            box.item(btn("返回"){render(true)})
        }
        add("诊断") {
            val box=panel(screen)
            val info=Channel.lastActive ?: Channel.status
            box.item(label("守护端诊断 · 最近活动状态",18,ink,true))
            box.item(label(if(info==null) "未连接" else "输出  ${info.optString("backend")}\n可读设备  ${info.optInt("devices")}\n权限受限节点  ${info.optInt("denied")}\n累计输入  ${info.optLong("events")}\n输入丢帧重置  ${info.optLong("input_resets")}\n输出恢复  ${info.optLong("recoveries")}\n布局回中  ${info.optLong("recenters")}\n触点申请被拒  ${info.optLong("refused")}\n${Channel.issue}",14,muted))
            box.item(btn("返回",true){render(true)})
        }
        add("结束映射") { stopSelf() }
        val scroller=HorizontalScrollView(this).apply { addView(strip) }
        screen.addView(scroller,FrameLayout.LayoutParams(-2,-2,Gravity.TOP or Gravity.CENTER_HORIZONTAL).apply { topMargin=dp(25) })
    }
    private fun panel(screen: FrameLayout): LinearLayout {
        val blocker=FrameLayout(this).apply { setBackgroundColor(0x55000000);isClickable=true }
        val box=stack().apply { background=round(Color.WHITE);setPadding(dp(16),dp(14),dp(16),dp(16)) }
        val scroll=ScrollView(this).apply { addView(box) }
        blocker.addView(scroll,FrameLayout.LayoutParams(minOf(dp(370),dimensions.x-dp(20)),-2,Gravity.CENTER).apply {
            topMargin=dp(30);bottomMargin=dp(30)
        })
        screen.addView(blocker,FrameLayout.LayoutParams(-1,-1))
        return box
    }
    private fun slider(box: LinearLayout, title:String, low:Int, high:Int, initial:Int, change:(Int)->Unit) {
        val text=label("$title   $initial",13,ink,true)
        box.item(text)
        box.item(SeekBar(this).apply {
            max=high-low
            progress=initial-low
            setOnSeekBarChangeListener(object:SeekBar.OnSeekBarChangeListener{
                override fun onProgressChanged(bar: SeekBar, value: Int, user: Boolean) {
                    text.text="$title   ${low+value}";change(low+value)
                }
                override fun onStartTrackingTouch(bar: SeekBar) {}
                override fun onStopTrackingTouch(bar: SeekBar) {}
            })
        })
    }
    private fun editKey(screen:FrameLayout,index:Int,initial:JSONObject) {
        // Re-entering from a nested editor replaces its panels, keeping the draft.
        while(screen.childCount>0 && screen.getChildAt(screen.childCount-1) is FrameLayout)
            screen.removeViewAt(screen.childCount-1)
        val box=panel(screen)
        val b=JSONObject(initial.toString())
        val a=b.getJSONObject("action")
        val kind=a.getString("type")
        val list=requireNotNull(draft).getJSONArray("bindings")
        box.item(label("键位设置",19,ink,true))
        val spinner=Spinner(this).apply {
            adapter=ArrayAdapter(this@OverlayService,android.R.layout.simple_spinner_dropdown_item,Layouts.titles)
            setSelection(Layouts.kinds.indexOf(kind))
        }
        box.item(spinner)
        val opt=b.optJSONObject("params")?:JSONObject().also{b.put("params",it)}
        fun toggle(title:String,target:JSONObject,field:String){
            box.item(CheckBox(this).apply{text=title;isChecked=target.optBoolean(field);setOnCheckedChangeListener{_,v->target.put(field,v)}})
        }
        if(kind=="order")toggle("一次执行全部点，关闭后逐点推进",a,"all")
        if(kind=="look")toggle("环形选择投掷物",a,"ring")
        if(kind=="cast"){
            box.item(label("施法方向",13))
            box.item(Spinner(this).apply{
                adapter=ArrayAdapter(this@OverlayService,android.R.layout.simple_spinner_dropdown_item,listOf("鼠标","左摇杆","右摇杆","无方向立即施放"))
                setSelection(opt.optInt("direction"))
                onItemSelectedListener=object:AdapterView.OnItemSelectedListener{
                    override fun onItemSelected(p:AdapterView<*>?,v:View?,pos:Int,id:Long){opt.put("direction",pos)}
                    override fun onNothingSelected(p:AdapterView<*>?){}
                }
            })
            val target=a.getJSONObject("target")
            for(field in listOf("x","y"))slider(box,"取消区域 $field %",0,100,(target.getDouble(field)*100).toInt()){target.put(field,it/100.0)}
            number(box,"取消键扫描码",a,"cancel")
        }
        if(kind in listOf("hold","tap","repeat")) slider(box,"随机落点半径 ‰",0,100,(opt.optDouble("random",0.0)*1000).toInt()){opt.put("random",it/1000.0)}
        if(kind=="repeat")slider(box,"次数 · 0 表示按住循环",0,100,opt.optInt("burst")){opt.put("burst",it)}
        if(kind=="sight"){
            box.item(btn("拖画视角范围"){
                drawBounds(screen){bounds->
                    val pt=b.getJSONObject("at")
                    val x=pt.getDouble("x");val y=pt.getDouble("y")
                    if(x>bounds.getDouble(0)&&x<bounds.getDouble(2)&&y>bounds.getDouble(1)&&y<bounds.getDouble(3))
                        opt.put("bounds",bounds)
                    else toast("绘制范围需要包含视角中心")
                    editKey(screen,index,b)
                }
            })
            if(opt.has("bounds"))box.item(btn("恢复半径边界"){opt.remove("bounds");editKey(screen,index,b)})
        }
        box.item(label("Linux 扫描码 · 聚焦下方后可按外接键盘录入",12,muted))
        val key=EditText(this).apply {
            inputType=android.text.InputType.TYPE_CLASS_NUMBER
            setText(b.getInt("key").toString())
            setOnKeyListener { _,code,event ->
                if (event.scanCode>0 && event.deviceId>0 && code!=KeyEvent.KEYCODE_BACK) {
                    if (event.action==KeyEvent.ACTION_DOWN) setText(event.scanCode.toString())
                    true
                } else false
            }
        }
        key.setOnLongClickListener{key.text.clear();true}
        box.item(key)
        val directions=JSONObject()
        if(kind=="pad"){
            val codes=a.getJSONArray("keys")
            box.item(label("上方主键控制向上，其余三个方向可分别录入。",12,muted))
            for(i in 1..3){
                directions.put(i.toString(),codes.getInt(i))
                number(box,listOf("上","左","下","右")[i]+" · 扫描码",directions,i.toString())
            }
        }
        box.item(label("修饰键扫描码 · 多个用空格分开",12,muted))
        val mods=EditText(this).apply{setSingleLine();setText(b.optJSONArray("modifiers")?.join(" ").orEmpty())}
        box.item(mods)
        fun numeric(field:String,title:String,scale:Int,lo:Int,hi:Int) {
            if (a.has(field)) slider(box,title,lo,hi,(a.getDouble(field)*scale).toInt()) {
                if(scale==1) a.put(field,it) else a.put(field,it.toDouble()/scale)
            }
        }
        numeric("sx","水平灵敏度 × 100",100,1,600)
        numeric("sy","垂直灵敏度 × 100",100,1,600)
        numeric("smooth","平滑 %",100,0,95)
        numeric("accel","加速度 × 100",100,0,400)
        numeric("dead","死区 × 100",100,0,90)
        numeric("radius","半径 %",100,1,45)
        numeric("idle","空闲抬指 ms · 0 关闭",1,0,600)
        numeric("ms","按住 ms",1,1,5000)
        numeric("interval","连点间隔 ms",1,1,1000)
        if(kind=="stick") {
            box.item(CheckBox(this).apply {
                text="右摇杆"
                isChecked=a.optInt("axis")==1
                setOnCheckedChangeListener { _,checked -> a.put("axis",if(checked)1 else 0) }
            })
            box.item(CheckBox(this).apply {
                text="反转 Y 轴"
                isChecked=a.optBoolean("invert")
                setOnCheckedChangeListener { _,checked -> a.put("invert",checked) }
            })
        }
        if(kind=="macro") {
            val steps=a.getJSONArray("steps")
            val ops=(0 until steps.length()).map{steps.getJSONObject(it).getString("op")}
            val slides=ops.count{it=="slide"}
            val trailingOps=if("release" in ops)listOf("release","up") else listOf("up")
            if(slides>0 && ops==(listOf("down")+List(slides){"slide"}+trailingOps)){
                val total=(1..slides).sumOf{steps.getJSONObject(it).getInt("ms")}
                slider(box,"整条滑动时长 ms",slides,5000,total){ms->
                    for(j in 1..slides)steps.getJSONObject(j).put("ms",ms*j/slides-ms*(j-1)/slides)
                }
                box.item(CheckBox(this).apply {
                    text="停在终点，松键时抬起（单次滑动）"
                    isChecked="release" in ops
                    setOnCheckedChangeListener{_,enabled->
                        if(enabled){
                            val up=steps.remove(steps.length()-1)
                            steps.put(JSONObject().put("op","release")).put(up)
                        }else steps.remove(steps.length()-2)
                    }
                })
            }
            box.item(btn("编辑宏指令 · ${steps.length()} 步",true){
                macroEditor(screen,steps){editKey(screen,index,b)}
            })
            box.item(CheckBox(this).apply {
                text="按住循环（与等待松键互斥）"
                isChecked=a.optBoolean("repeat")
                setOnCheckedChangeListener { _,checked -> a.put("repeat",checked) }
            })
            for (n in 0 until minOf(16,steps.length())) {
                val step=steps.getJSONObject(n)
                if (slides==0 && step.has("ms")) slider(box,"第 ${n+1} 步 · ms",1,2000,step.getInt("ms")) { step.put("ms",it) }
            }
        }
        if(kind=="fire"){
            slider(box,"开火连点时长 ms · 0 为按住",0,500,opt.optInt("fire_ms")){opt.put("fire_ms",it)}
            slider(box,"开火间隔 ms",0,500,opt.optInt("fire_gap")){opt.put("fire_gap",it)}
            number(box,"压枪修饰键 · 0 自动",opt,"recoil_key")
            val speeds=EditText(this).apply{hint="分段速度 -100 到 100";setText(a.getJSONArray("recoil").join(" "))}
            box.item(speeds)
            box.item(btn("使用分段速度（每段 50 ms）"){
                runCatching{val values=parseNumbers(speeds.text.toString());require(values.all{it in -100..100});a.put("recoil",JSONArray(values));toast("已应用分段参数")}.onFailure{toast("速度应为 -100 至 100 的整数")}
            })
        }
        if(kind=="fire") slider(box,"上下拖动 · 每段 50 ms",-100,100,a.getJSONArray("recoil").optInt(0,0)) { value ->
            a.put("recoil",org.json.JSONArray(List(40){ value }))
        }
        box.item(label("改变类型将使用该类型的默认参数。高级宏、修饰键和轨迹可在首页编辑 JSON。",12,muted))
        box.row(btn("返回"){render(true)},btn("应用",true){
            runCatching {
                val k=key.text.toString().toInt()
                val newType=Layouts.kinds[spinner.selectedItemPosition]
                val next=if (kind==newType) b.put("key",k) else {
                    val at=b.getJSONObject("at")
                    Layouts.binding(newType,k,at.getDouble("x"),at.getDouble("y"))
                }
                next.put("modifiers",JSONArray(parseNumbers(mods.text.toString())))
                if (newType=="pad") {
                    val arrows=next.getJSONObject("action").getJSONArray("keys").put(0,k)
                    if(kind=="pad")for(i in 1..3)arrows.put(i,directions.getInt(i.toString()))
                }
                val trial=JSONObject(requireNotNull(draft).toString())
                val keys=trial.getJSONArray("bindings")
                if(index<0)keys.put(next) else keys.put(index,next)
                val issue=requireNotNull(Bridge.validate(trial.toString()))
                require(issue.isEmpty()){issue}
                draft=trial
                render(true)
            }.onFailure { toast(it.message ?: "参数不正确") }
        })
        if(index>=0) box.item(btn("复制并改键"){editKey(screen,-1,JSONObject(b.toString()))})
        if(index>=0)box.item(btn("删除键位"){list.remove(index);render(true)})
    }
    private fun parseNumbers(text:String)=text.trim().split(' ', ',', '，','\n','\t').filter{it.isNotBlank()}.map{it.toInt()}

    private fun number(box:LinearLayout,caption:String,target:JSONObject,field:String){
        box.item(label(caption,13,muted))
        val key=EditText(this).apply{
            inputType=android.text.InputType.TYPE_CLASS_NUMBER
            setText(target.optInt(field).toString())
            setOnLongClickListener{text.clear();true}
            setOnKeyListener{_,code,event->
                if(event.deviceId>0&&event.scanCode>0&&code!=KeyEvent.KEYCODE_BACK){
                    if(event.action==KeyEvent.ACTION_DOWN)setText(event.scanCode.toString())
                    true
                }else false
            }
            addTextChangedListener(object:android.text.TextWatcher{
                override fun beforeTextChanged(s:CharSequence?,start:Int,count:Int,after:Int){}
                override fun onTextChanged(s:CharSequence?,start:Int,before:Int,count:Int){}
                override fun afterTextChanged(s:android.text.Editable?){target.put(field,s.toString().toIntOrNull()?:0)}
            })
        }
        box.item(key)
    }
    private fun shortcuts(screen:FrameLayout){
        val box=panel(screen)
        val config=requireNotNull(draft)
        val data=JSONObject(config.optJSONObject("tuning")?.toString()?:"{}")
        box.item(label("快捷设置",19,ink,true))
        box.item(label("焦点移入后按外接键盘录入，长按清除。0 代表关闭，F10 由系统保留。",13,muted))
        val toggles=listOf("cursor" to "使用自定义鼠标光标","stick_cursor" to "非视角模式用右摇杆控制光标","stop_at_edge" to "视角到达边界时停止","quick_turn" to "快速拨动两次右摇杆转身")
        for((name,title)in toggles)box.item(CheckBox(this).apply{
            text=title
            isChecked=data.optBoolean(name)
            setOnCheckedChangeListener{_,v->data.put(name,v)}
        })
        slider(box,"光标速度 %",10,400,data.optInt("cursor_speed",100)){data.put("cursor_speed",it)}
        slider(box,"精瞄速度 %",1,100,data.optInt("precision_percent",40)){data.put("precision_percent",it)}
        if(!data.has("precision_percent"))data.put("precision_percent",40)
        for((field,title)in listOf("cursor_click" to "光标点击键（如手柄 A 键 304）","walk" to "按住步行","sprint" to "按住快跑","precision" to "按住精瞄",
            "zoom_key" to "按住并滚动滚轮缩放","layout_key" to "切换布局","hide_key" to "隐藏或显示键位"))number(box,title,data,field)
        box.row(btn("取消"){render(true)},btn("应用",true){config.put("tuning",data);render(true)})
    }

    private fun drawBounds(screen:FrameLayout,done:(JSONArray)->Unit) {
        val shade=FrameLayout(this).apply{setBackgroundColor(0x55000000);isClickable=true}
        val region=View(this).apply{background=round(0x3341FFA0,4).apply{setStroke(dp(2),mint)}}
        shade.addView(region,FrameLayout.LayoutParams(0,0))
        shade.addView(btn("拖动绘制包含视角中心的矩形 · 点此取消"){render(true)},
            FrameLayout.LayoutParams(-2,-2,Gravity.TOP or Gravity.CENTER_HORIZONTAL).apply{topMargin=dp(28)})
        var x=0f;var y=0f
        shade.setOnTouchListener{_,ev->
            if(ev.actionMasked==MotionEvent.ACTION_DOWN){x=ev.x;y=ev.y}
            val l=minOf(x,ev.x).toInt();val t=minOf(y,ev.y).toInt()
            val w=abs(x-ev.x).toInt();val h=abs(y-ev.y).toInt()
            region.layoutParams=FrameLayout.LayoutParams(w,h).apply{leftMargin=l;topMargin=t}
            if(ev.actionMasked==MotionEvent.ACTION_UP&&w>dp(30)&&h>dp(30)){
                val width=shade.width.toDouble();val height=shade.height.toDouble()
                shade.removeAllViews()
                screen.removeView(shade)
                done(JSONArray(listOf(l/width,t/height,(l+w)/width,(t+h)/height)))
            }
            true
        }
        screen.addView(shade,FrameLayout.LayoutParams(-1,-1))
    }
    private fun recordPath(screen:FrameLayout,order:Boolean){
        val points=mutableListOf<JSONObject>()
        val paint=android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply{
            color=mint;strokeWidth=dp(3).toFloat()
        }
        val draw=object:View(this){
            override fun onDraw(canvas:android.graphics.Canvas){
                var lastX=0f;var lastY=0f
                for((i,p)in points.withIndex()){
                    val x=p.getDouble("x").toFloat()*width;val y=p.getDouble("y").toFloat()*height
                    if(i>0&&!order)canvas.drawLine(lastX,lastY,x,y,paint)
                    canvas.drawCircle(x,y,dp(if(order)9 else 3).toFloat(),paint)
                    lastX=x;lastY=y
                }
            }
            override fun onTouchEvent(e:MotionEvent):Boolean{
                if(e.actionMasked==MotionEvent.ACTION_DOWN&&!order)points.clear()
                if(e.actionMasked==MotionEvent.ACTION_DOWN||(!order&&e.actionMasked==MotionEvent.ACTION_MOVE)){
                    val x=(e.x/width).toDouble().coerceIn(0.0,1.0)
                    val y=(e.y/height).toDouble().coerceIn(0.0,1.0)
                    val prev=points.lastOrNull()
                    if(points.size<(if(order)64 else 180) && (order||prev==null||
                        kotlin.math.hypot(x-prev.getDouble("x"),y-prev.getDouble("y"))>.006)){
                        points.add(Layouts.point(x,y));invalidate()
                    }
                }
                return true
            }
        }
        draw.setBackgroundColor(0x55000000)
        screen.addView(draw,FrameLayout.LayoutParams(-1,-1))
        val strip=LinearLayout(this)
        strip.addView(btn("取消"){render(true)})
        strip.addView(btn("撤销"){if(points.isNotEmpty())points.removeAt(points.lastIndex);draw.invalidate()})
        strip.addView(btn(if(order)"完成点选" else "完成轨迹",true){
            if(points.size<2){toast("至少需要两个位置");return@btn}
            val first=points.first()
            val bindings=requireNotNull(draft).getJSONArray("bindings")
            val taken=(0 until bindings.length()).map{bindings.getJSONObject(it).getInt("key")}
            val candidate=(18..200).first{it!=68 && it !in taken}
            val b=Layouts.binding(if(order)"order" else "macro",candidate,first.getDouble("x"),first.getDouble("y"))
            val a=b.getJSONObject("action")
            if(order)a.put("points",JSONArray(points))
            else{
                val steps=JSONArray().put(JSONObject().put("op","down").put("at",first).put("finger",0))
                for(pt in points.drop(1))steps.put(JSONObject().put("op","slide").put("finger",0).put("to",pt).put("ms",max(2,350/(points.size-1))))
                steps.put(JSONObject().put("op","up").put("finger",0))
                a.put("steps",steps)
            }
            editKey(screen,-1,b)
        })
        screen.addView(strip,FrameLayout.LayoutParams(-2,-2,Gravity.TOP or Gravity.CENTER_HORIZONTAL).apply{topMargin=dp(30)})
    }

    private fun macroEditor(screen:FrameLayout,steps:JSONArray,finish:()->Unit){
        val box=panel(screen)
        box.item(label("宏指令",19,ink,true))
        box.item(label("点击步骤可修改参数或移动位置。触点编号 0–9，坐标为屏幕百分比。",13,muted))
        val names=linkedMapOf("down" to "按下","up" to "抬起","slide" to "滑动","pair_slide" to "双指滑动",
            "wait" to "等待","key_down" to "按下映射键","key_up" to "松开映射键","restore" to "恢复物理按键",
            "release" to "等待触发键松开","mode" to "切换射击模式","loop" to "循环开始","end_loop" to "循环结束")
        val list=stack()
        box.item(list)
        lateinit var refresh:()->Unit
        fun editStep(n:Int,initial:JSONObject){
            val row=panel(screen)
            val item=JSONObject(initial.toString())
            val type=item.getString("op")
            row.item(label(names[type]?:type,18,ink,true))
            if(type in listOf("down","slide","up"))number(row,"触点编号",item,"finger")
            if(type=="pair_slide"){number(row,"第一指",item,"first");number(row,"第二指",item,"second")}
            if(type=="key_down"||type=="key_up")number(row,"已绑定的非宏键扫描码",item,"key")
            if(type=="loop")number(row,"循环次数 1–999",item,"count")
            if(type in listOf("wait","slide","pair_slide"))number(row,"时长 ms",item,"ms")
            if(type=="mode")row.item(CheckBox(this).apply{
                text="进入射击模式，取消勾选表示退出";isChecked=item.optBoolean("locked")
                setOnCheckedChangeListener{_,v->item.put("locked",v)}
            })
            for(name in listOf("at","to","other")){
                val pt=item.optJSONObject(name)?:continue
                for(axis in listOf("x","y"))slider(row,"$name · $axis %",0,100,(100*pt.optDouble(axis,.5)).toInt()){pt.put(axis,it/100.0)}
            }
            fun back(){screen.removeView(row.parent.parent as View);refresh()}
            if(n<steps.length()){
                fun swap(index:Int){
                    if(index in 0 until steps.length()){
                        val tmp=steps.getJSONObject(index);steps.put(index,item);steps.put(n,tmp);back()
                    }
                }
                row.row(btn("上移"){swap(n-1)},btn("下移"){swap(n+1)},btn("删除"){steps.remove(n);back()})
            }
            row.row(btn("取消"){back()},btn("应用",true){steps.put(n,item);back()})
        }
        refresh={
            list.removeAllViews()
            for(i in 0 until steps.length()){
                val s=steps.getJSONObject(i)
                val op=s.getString("op")
                val extra=when {
                    s.has("ms")->"  ${s.getInt("ms")} ms"
                    s.has("finger")->"  #${s.getInt("finger")}"
                    s.has("key")->"  ${s.getInt("key")}"
                    s.has("count")->"  × ${s.getInt("count")}"
                    else->""
                }
                list.item(btn("${i+1}   ${names[op]}$extra"){editStep(i,s)})
            }
        }
        val picker=Spinner(this).apply{adapter=ArrayAdapter(this@OverlayService,android.R.layout.simple_spinner_dropdown_item,names.values.toList())}
        box.item(picker)
        box.row(btn("添加步骤"){
            if(steps.length()>=256){toast("最多 256 步");return@btn}
            val op=names.keys.elementAt(picker.selectedItemPosition)
            val item=JSONObject().put("op",op)
            when(op){
                "down"->item.put("finger",0).put("at",Layouts.point(.5,.5))
                "up"->item.put("finger",0)
                "slide"->item.put("finger",0).put("ms",150).put("to",Layouts.point(.6,.5))
                "pair_slide"->item.put("first",0).put("second",1).put("ms",180).put("to",Layouts.point(.3,.5)).put("other",Layouts.point(.7,.5))
                "wait"->item.put("ms",80)
                "key_down","key_up"->item.put("key",57)
                "mode"->item.put("locked",true)
                "loop"->item.put("count",2)
            }
            editStep(steps.length(),item)
        },btn("完成",true){finish()})
        refresh()
    }
}
