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
    private var draft: JSONObject? = null
    private var layer: FrameLayout? = null
    private var ball: TextView? = null
    private var lastState = ""
    private var useMarker = true
    private var opacity = 65
    private var size = 46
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
                if (draft == null) {
                    val s = Channel.status
                    val state = when {
                        paused -> "暂停"
                        s == null -> "离线"
                        !s.optBoolean("active") -> "待命"
                        !s.optBoolean("enabled") -> "F10"
                        s.optInt("devices") == 0 -> "外设"
                        s.optBoolean("locked") -> "视角"
                        else -> "流键"
                    }
                    if (lastState != state) {
                        lastState = state
                        ball?.text = state
                        render(false)
                    }
                }
            } else {
                if (visible) hide()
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
        useMarker = store.prefs.getBoolean("marker:$pkg", true)
        opacity = store.prefs.getInt("opacity:$pkg", 65)
        size = store.prefs.getInt("size:$pkg", 46)
        channel()
        render(false)
        addBall()
    }
    private fun channel() {
        if (!visible || paused || draft != null) { Channel.load(null); return }
        val profile = store.read(pkg).put("width", dimensions.x).put("height", dimensions.y)
        Channel.load(profile.toString())
    }
    private fun remove(view: View?) { if (view != null) runCatching { wm.removeViewImmediate(view) } }
    private fun hide() {
        visible = false
        draft = null
        lastState = ""
        Channel.load(null)
        remove(layer); layer = null
        remove(ball); ball = null
    }
    override fun onDestroy() { handler.removeCallbacksAndMessages(null); hide(); super.onDestroy() }
    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        hide()
    }
    private fun addBall() {
        val p = params(false, true)
        p.x = store.prefs.getInt("x", dp(8)).coerceIn(0, max(0, dimensions.x-p.width))
        p.y = store.prefs.getInt("y", dp(120)).coerceIn(0, max(0, dimensions.y-p.height))
        val handle = label(lastState.ifBlank { "流键" }, 12, Color.WHITE, true).apply {
            background = round(sea, 28)
            gravity = Gravity.CENTER
            setOnClickListener {
                draft = store.read(pkg)
                channel()
                remove(ball); ball = null
                render(true)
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
        if (edit) screen.setBackgroundColor(0x42081620)
        if (useMarker && !paused && (edit || lastState == "视角")) {
            screen.addView(label("＋", 26, Color.rgb(105,255,206), true).apply { gravity = Gravity.CENTER },
                FrameLayout.LayoutParams(dp(52),dp(52),Gravity.CENTER))
        }
        val profile = draft ?: store.read(pkg)
        val keys = profile.getJSONArray("bindings")
        if (edit || (!paused && opacity > 0 && lastState != "F10")) {
            for (i in 0 until keys.length()) marker(screen, keys.getJSONObject(i), i, edit)
        }
        if (edit) toolbar(screen)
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
                store.prefs.edit().putBoolean("marker:$pkg",useMarker).putInt("size:$pkg",size).putInt("opacity:$pkg",opacity).apply()
                hide();showSession()
            }.onFailure { toast(it.message ?: "保存失败") }
        }
        add("取消") { hide();showSession() }
        add("＋ 键位") { editKey(screen,-1,Layouts.binding("hold",18,.5,.5)) }
        add("显示") {
            val box=panel(screen)
            slider(box,"透明度",0,100,opacity){opacity=it}
            slider(box,"标记尺寸",30,82,size){size=it}
            box.item(btn("准星 · "+if(useMarker)"开启" else "关闭") { useMarker=!useMarker;render(true) })
            box.item(btn("返回",true){render(true)})
        }
        add("布局 ${store.slot(pkg)+1} / 3") {
            val box=panel(screen)
            box.item(label("切换将放弃未保存的编辑",16,ink,true))
            box.row(btn("返回"){render(true)},btn("切换",true){store.switch(pkg);hide();showSession()})
        }
        add("诊断") {
            val box=panel(screen)
            val info=Channel.status
            box.item(label("守护端诊断",18,ink,true))
            box.item(label(if(info==null) "未连接" else "输出  ${info.optString("backend")}\n可读设备  ${info.optInt("devices")}\n权限受限节点  ${info.optInt("denied")}\n累计输入  ${info.optLong("events")}\n${Channel.issue}",14,muted))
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
        box.item(key)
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
        numeric("idle","空闲抬指 ms",1,10,600)
        numeric("ms","按住 ms",1,1,1500)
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
            box.item(CheckBox(this).apply {
                text="按住循环"
                isChecked=a.optBoolean("repeat")
                setOnCheckedChangeListener { _,checked -> a.put("repeat",checked) }
            })
            for (n in 0 until minOf(16,steps.length())) {
                val step=steps.getJSONObject(n)
                if (step.has("ms")) slider(box,"第 ${n+1} 步 · ms",1,2000,step.getInt("ms")) { step.put("ms",it) }
            }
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
                if (newType=="pad") next.getJSONObject("action").getJSONArray("keys").put(0,k)
                val trial=JSONObject(requireNotNull(draft).toString())
                val keys=trial.getJSONArray("bindings")
                if(index<0)keys.put(next) else keys.put(index,next)
                val issue=requireNotNull(Bridge.validate(trial.toString()))
                require(issue.isEmpty()){issue}
                draft=trial
                render(true)
            }.onFailure { toast(it.message ?: "参数不正确") }
        })
        if(index>=0)box.item(btn("删除键位"){list.remove(index);render(true)})
    }
}
