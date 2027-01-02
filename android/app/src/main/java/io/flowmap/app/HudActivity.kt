package io.flowmap.app

import android.app.*
import android.content.Intent
import android.graphics.*
import android.media.projection.MediaProjectionManager
import android.os.*
import android.provider.Settings
import android.view.*
import android.widget.*
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.nio.ByteBuffer
import java.util.Locale
import java.util.UUID
import java.util.concurrent.Executors
import kotlin.math.min

/** The picker grants access to one screenshot. Only user-selected small crops are persisted. */
@Suppress("DEPRECATION")
class HudActivity:Activity(){
    private lateinit var pkg:String
    private lateinit var store:Store
    private var slot=0
    private lateinit var cfg:JSONObject
    private lateinit var hud:JSONObject
    private lateinit var states:JSONObject
    private lateinit var box:CropView
    private lateinit var body:LinearLayout
    private lateinit var summary:TextView
    private lateinit var samples:TextView
    private lateinit var preview:ImageView
    private var bitmap:Bitmap?=null
    private var region="primary"
    private val labels=linkedMapOf("primary" to "一号位图标","secondary" to "二号位图标","active_marker" to "选中标记")
    private val io=Executors.newSingleThreadExecutor()
    private var busy=false
    private var source=""
    // A copied layout may still reference a removed sample.
    private val touched=mutableSetOf<String>()
    private fun collectUnused() {
        val refs=store.prefs.all.filterKeys{it.startsWith("weapons:")}.values.filterIsInstance<String>()
        val unused=touched.filter { path->refs.none{it.contains(path.substringAfterLast('/'))} }
        io.execute{for(name in unused) File(filesDir,name).delete()}
    }
    private val path get()="weapons:$pkg:$slot"
    private fun message(text:String){summary.text=text}
    private fun JSONObject.obj(key:String)=optJSONObject(key) ?: JSONObject().also{put(key,it)}
    private fun JSONObject.array(key:String)=optJSONArray(key) ?: JSONArray().also{put(key,it)}
    private fun guns()=Weapons.list(cfg).filter{it.optBoolean("enabled")}
    private fun ready():Boolean {
        if(busy) toast("正在处理，请稍候")
        return !busy
    }
    override fun onCreate(saved:Bundle?){
        super.onCreate(saved)
        System.loadLibrary("mappingd")
        pkg=intent.getStringExtra("target") ?: run {finish();return}
        store=Store(this)
        slot=saved?.getInt("slot") ?: store.slot(pkg)
        cfg=saved?.getString("cfg")?.let{JSONObject(it)} ?: store.weapons(pkg,slot)
        source=saved?.getString("source") ?: store.weapons(pkg,slot).toString()
        hud=cfg.obj("hud")
        states=cfg.obj("vision").obj("states")
        val scroll=ScrollView(this).apply {
            setBackgroundColor(paper)
            setOnApplyWindowInsetsListener { v,i ->
                v.setPadding(i.systemWindowInsetLeft,i.systemWindowInsetTop,i.systemWindowInsetRight,i.systemWindowInsetBottom);i
            }
        }
        body=stack().apply{setPadding(dp(14),dp(10),dp(14),dp(36))}
        scroll.addView(body)
        setContentView(scroll)
        body.item(label("武器栏校准",24,ink,true))
        body.item(label(store.name(pkg,slot)+"  ·  "+pkg,13,sea))
        val vision=cfg.obj("vision")
        val fresh=states.length()==0 && guns().none{(it.optJSONArray("templates")?.length() ?: 0)>0}
        for((key,title) in listOf("align_icons" to "白色枪形对齐 · 抑制左下角弹量","gold_strip" to "横排双槽 · 黄色顶边识别")){
            val enable=vision.optBoolean(key,fresh && pkg=="com.tencent.tmgp.pubgmhd")
            vision.put(key,enable)
            body.item(Switch(this).apply{
                text=title;setTextColor(ink);isChecked=enable
                setOnCheckedChangeListener{_,value->vision.put(key,value)}
            })
        }
        body.item(label("黄色顶边模式请用一条窄横框跨过两个武器槽的上边线，左右各占一半。线下保留至少 4 像素暗底。竖排或其他颜色请关闭此模式。",13,muted))
        body.item(label("① 选一张完整游戏截图。依次框住两个亮色枪械图标，避开数字和边框。再用一个固定框圈住能区分两种选中状态的高亮条。",14))
        body.row(btn("选择截图",true){
            if(ready())startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT).setType("image/*").addCategory(Intent.CATEGORY_OPENABLE),31)
        },btn("试识别"){runBank(false)})
        body.item(btn("偏移测试 · 选择截图实际枪名"){
            val rows=guns()
            AlertDialog.Builder(this).setTitle("这张图实际手持什么？")
                .setItems((listOf("未知 / 空手 / 遮挡")+rows.map{it.getString("name")}).toTypedArray()){_,i->
                    runBank(false,if(i==0)"" else rows[i-1].getString("id"))
                }.show()
        })
        val menu=Spinner(this).apply {
            adapter=ArrayAdapter(this@HudActivity,android.R.layout.simple_spinner_dropdown_item,labels.values.toList())
            onItemSelectedListener=object:AdapterView.OnItemSelectedListener{
                override fun onItemSelected(p:AdapterView<*>?,v:View?,i:Int,id:Long){region=labels.keys.elementAt(i);refresh()}
                override fun onNothingSelected(p:AdapterView<*>?){}
            }
        }
        body.item(menu)
        body.row(btn("精调像素"){fineTune()},btn("清除选框"){if(ready()){hud.remove(region);refresh()}})
        box=CropView()
        body.addView(box,LinearLayout.LayoutParams(-1,dp(260)))
        preview=ImageView(this).apply{setBackgroundColor(ink);scaleType=ImageView.ScaleType.FIT_CENTER}
        body.addView(preview,LinearLayout.LayoutParams(-1,dp(66)))
        summary=label("拖动框选，下方预览实际裁剪区域。更换截图会保留选框。",14,sea,true)
        body.item(summary)
        body.item(label("② 分别在一号位、二号位高亮的截图中，录入对应标记。两个标记共用同一个选中区域。",14))
        body.row(btn("录入一号高亮"){record(states,"primary","active_marker")},btn("录入二号高亮"){record(states,"secondary","active_marker")})
        body.item(label(if(vision.optBoolean("builtin")) "③ 已开启内置库。内置型号可跳过枪形录入，直接试识别。自定义型号仍需录入图标。"
            else "③ 选定图标所在的槽位并指定枪名。可用不同画质的截图追加模板。试识别时请换一张截图验证。",14))
        body.row(btn("录入一号图标"){choose("primary")},btn("录入二号图标"){choose("secondary")})
        samples=label("",14,muted)
        body.item(samples)
        body.row(btn("移除模板"){removeTemplate()},btn("保存校准"){save()})
        val debug=cfg.obj("debug")
        body.item(Switch(this).apply{
            text="记录识别分数和耗时到本机日志";setTextColor(ink)
            isChecked=debug.optBoolean("enabled")
            setOnCheckedChangeListener {_,checked->debug.put("enabled",checked)}
        })
        body.item(label("④ 允许系统共享目标游戏画面。整个屏幕共享可能包含其他可见内容。只在本机处理，不保存实时画面。退出游戏、停止共享或点击采集通知即可结束。",14))
        body.item(btn("保存并授权启动游戏",true){runBank(true)})
        body.item(btn("查看上次采集统计"){
            AlertDialog.Builder(this).setTitle("当前布局 · 上次正常结束的采集")
                .setMessage(store.prefs.getString("hudStats:$pkg:$slot","暂无记录"))
                .setPositiveButton("知道了",null).show()
        })
        body.item(btn("返回枪械设置"){finish()})
        refresh()
    }
    override fun onSaveInstanceState(out:Bundle){
        out.putInt("slot",slot);out.putString("cfg",cfg.toString());out.putString("source",source)
        super.onSaveInstanceState(out)
    }
    override fun onDestroy(){if(isFinishing)collectUnused();io.shutdown();super.onDestroy()}
    private fun save():Boolean=runCatching {
        check(ready())
        check(store.slot(pkg)==slot && store.weapons(pkg,slot).toString()==source){"布局已变更，请重新进入"}
        require(labels.keys.all{hud.has(it)}){"请先完成三个选框"}
        val issue=Bridge.validateWeapons(store.read(pkg).toString(),cfg.toString())
        require(issue==""){issue ?: "无效的配置"}
        source=cfg.toString()
        store.prefs.edit().putString(path,source).apply()
        collectUnused()
        message("已保存至当前布局")
        true
    }.getOrElse{toast(it.message ?: "保存失败");false}

    private val presets by lazy { Weapons.catalog(requireNotNull(Bridge.builtinWeapons())) }
    private fun refresh(){
        if(!::samples.isInitialized)return
        box.invalidate()
        val bmp=bitmap
        preview.setImageBitmap(runCatching{crop(region)}.getOrNull())
        samples.text=buildString {
            append(labels.entries.joinToString("  "){it.value+if(hud.has(it.key))" ✓" else " —"})
            append("\n高亮模板  ① "+(states.optJSONArray("primary")?.length() ?: 0)+"    ② "+(states.optJSONArray("secondary")?.length() ?: 0))
            for(w in guns()){
                val model=if(cfg.optJSONObject("vision")?.optBoolean("builtin")==true)presets[w.getString("id")] else null
                append("\n"+w.getString("name")+(if(model!=null)" · 内置 $model" else "")+" · 自定义 "+(w.optJSONArray("templates")?.length() ?: 0)+" 张")
            }
        }
        if(bmp!=null)message("当前 · ${labels[region]}    ${bmp.width} × ${bmp.height}")
    }
    private fun fineTune(){
        if(!ready())return
        val b=bitmap ?: run {toast("请先选择一张截图");return}
        val rect=runCatching{HudBox.pixels(hud.getJSONObject(region),b.width,b.height)}.getOrElse{
            toast("请先在截图上框选");return
        }
        val form=stack().apply{setPadding(dp(18),dp(4),dp(18),dp(8))}
        val fields=listOf("左","上","右","下").mapIndexed{i,name->
            val field=EditText(this).apply{
                inputType=android.text.InputType.TYPE_CLASS_NUMBER
                setText(rect[i].toString());selectAll()
            }
            form.row(label(name),field,btn("−"){field.setText(((field.text.toString().toIntOrNull() ?: 0)-1).toString())},
                btn("＋"){field.setText(((field.text.toString().toIntOrNull() ?: 0)+1).toString())})
            field
        }
        AlertDialog.Builder(this).setTitle(labels[region]+" · "+b.width+" × "+b.height)
            .setView(ScrollView(this).apply{addView(form)}).setNegativeButton("取消",null)
            .setPositiveButton("应用"){_,_->runCatching{
                val v=fields.map{it.text.toString().toInt()}
                require(v[0]>=0 && v[1]>=0 && v[2]<=b.width && v[3]<=b.height && v[2]>v[0] && v[3]>v[1])
                val r=HudBox.region(v[0].toFloat()/b.width,v[1].toFloat()/b.height,v[2].toFloat()/b.width,v[3].toFloat()/b.height)
                HudBox.pixels(r,b.width,b.height)
                hud.put(region,r);refresh()
            }.onFailure{toast("请检查选区边界，宽高至少 8 像素")}}.show()
    }
    private fun crop(key:String):Bitmap{
        val b=requireNotNull(bitmap){"请先选择截图"}
        val r=HudBox.pixels(requireNotNull(hud.optJSONObject(key)){"请先框选${labels[key]}"},b.width,b.height)
        return Bitmap.createBitmap(b,r[0],r[1],r[2]-r[0],r[3]-r[1])
    }
    private fun choose(key:String){
        val rows=guns()
        if(rows.isEmpty()){toast("请先启用至少一把枪械");return}
        AlertDialog.Builder(this).setTitle("选择${labels[key]}对应的枪械")
            .setItems(rows.map{it.getString("name")}.toTypedArray()){_,i->record(rows[i],"templates",key)}.show()
    }
    private fun record(row:JSONObject,field:String,key:String){
        if(!ready())return
        runCatching {
            val b=crop(key)
            require(b.width*b.height<=1024*1024){"选区过大"}
            val list=row.array(field)
            require(list.length()<16){"每类最多 16 张"}
            val path="hud/"+UUID.randomUUID().toString()+".png"
            touched.add(path)
            val f=File(filesDir,path)
            background({
                f.parentFile!!.mkdirs()
                f.outputStream().use{check(b.compress(Bitmap.CompressFormat.PNG,100,it))}
            }){
                list.put(path)
                refresh()
                message("已录入 · "+(row.optString("name").ifEmpty{if(field=="primary")"一号高亮" else "二号高亮"})+"，请记得保存")
            }
        }.onFailure {toast(it.message ?: "无法录入")}
    }
    private fun removeTemplate(){
        if(!ready())return
        val groups=mutableListOf<Pair<String,JSONArray>>()
        for((k,title) in listOf("primary" to "一号高亮","secondary" to "二号高亮"))
            states.optJSONArray(k)?.let{groups.add(title to it)}
        for(w in Weapons.list(cfg)) w.optJSONArray("templates")?.let{groups.add(w.getString("name") to it)}
        val choices=groups.flatMap{(n,a)->(0 until a.length()).map{i-> Triple("$n  ·  第 ${i+1} 张",a,i)}}
        if(choices.isEmpty()){toast("暂无模板");return}
        AlertDialog.Builder(this).setTitle("移除当前布局的模板").setItems(choices.map{it.first}.toTypedArray()){_,i->
            val (_,a,j)=choices[i]
            val name=a.getString(j)
            if(name.matches(Regex("hud/[a-f0-9-]{36}[.]png")))touched.add(name)
            a.remove(j);refresh();message("已从列表移除，保存后生效")
        }.show()
    }
    private fun <T> background(work:()->T,done:(T)->Unit) {
        busy=true
        io.execute{
            val result=runCatching {work()}
            runOnUiThread {
                busy=false
                if(!isFinishing && !isDestroyed) runCatching{done(result.getOrThrow())}
                    .onFailure {message(it.message ?: "读取失败");toast(summary.text.toString())}
            }
        }
    }
    private fun runBank(launch:Boolean,expected:String?=null){
        if(!ready())return
        if(launch){
            if(!cfg.optBoolean("enabled")){toast("请先返回启用枪械灵敏度");return}
            if(!usageAllowed() || !Settings.canDrawOverlays(this)){toast("请在首页开启使用情况与悬浮窗权限");return}
            if(CaptureService.live!=null){toast("请先停止上一场共享");return}
            if(!save())return
        }
        val bmp=bitmap
        val json=cfg.toString()
        background({
            try {
                val issue=Bridge.prepareHud(json,pkg,filesDir.absolutePath)
                check(issue==""){issue ?: "读取模板失败"}
                if(launch) "" else {
                    val b=requireNotNull(bmp){"请选择测试截图"}
                    val bytes=ByteBuffer.allocateDirect(b.byteCount)
                    b.copyPixelsToBuffer(bytes)
                    bytes.rewind()
                    if(expected!=null) requireNotNull(Bridge.probeHud(bytes,b.width,b.height,b.rowBytes,expected))
                    else requireNotNull(Bridge.readHud(bytes,b.width,b.height,b.rowBytes))
                }
            } finally {Bridge.clearHud()}
        }){result->
            if(launch) {
                val manager=getSystemService(MediaProjectionManager::class.java)!!
                startActivityForResult(manager.createScreenCaptureIntent(),32)
            } else {
                val r=JSONObject(result)
                if(expected!=null){
                    val verdict=when{
                        r.getInt("wrong")>0->"出现误选，请重新校准。"
                        r.getInt("outside")>0->"选区靠近边界，建议留出余量。"
                        r.getInt("no_slot")>0 && expected.isNotEmpty()->"请检查高亮条和两个槽的位置。"
                        r.getInt("rejected")>0->"建议补充其他画质下的图标。"
                        else->"请继续用其他场次的截图验证。"
                    }
                    message("同一张图 ±2 像素共 25 个位置\n符合 ${r.getInt("correct")} · 误选 ${r.getInt("wrong")} · 拒绝 ${r.getInt("rejected")} · 越界 ${r.getInt("outside")}\n$verdict")
                    return@background
                }
                val gun=guns().find{it.getString("id")==r.getString("id")}?.getString("name") ?: "未知 · 回退全局"
                message(String.format(Locale.ROOT,"%s   槽位 %d   标记 %.3f   图标 %.3f   分差 %.3f",
                    gun,r.getInt("slot"),r.getDouble("marker"),r.getDouble("score"),r.getDouble("margin")))
            }
        }
    }
    @Deprecated("Activity results")
    override fun onActivityResult(requestCode:Int,resultCode:Int,data:Intent?){
        super.onActivityResult(requestCode,resultCode,data)
        if(resultCode!=RESULT_OK || data==null)return
        if(requestCode==31){
            val uri=data.data ?: return
            background({
                val opt=BitmapFactory.Options().apply {inJustDecodeBounds=true}
                contentResolver.openInputStream(uri).use{BitmapFactory.decodeStream(it,null,opt)}
                require(opt.outWidth in 8..16384 && opt.outHeight in 8..16384){"无效截图"}
                while(maxOf(opt.outWidth,opt.outHeight)/opt.inSampleSize.coerceAtLeast(1)>3072)
                    opt.inSampleSize=opt.inSampleSize.coerceAtLeast(1)*2
                opt.inJustDecodeBounds=false
                opt.inPreferredConfig=Bitmap.Config.ARGB_8888
                val original=requireNotNull(contentResolver.openInputStream(uri).use{BitmapFactory.decodeStream(it,null,opt)})
                val (w,h)=HudBox.scaled(original.width,original.height)
                val scaled=Bitmap.createScaledBitmap(original,w,h,true)
                if(scaled.config==Bitmap.Config.ARGB_8888) scaled else requireNotNull(scaled.copy(Bitmap.Config.ARGB_8888,false))
            }){bitmap=it;refresh()}
        }else if(requestCode==32)runCatching {
            val game=requireNotNull(packageManager.getLaunchIntentForPackage(pkg)){"无法启动游戏"}
            val service=Intent(this,CaptureService::class.java).putExtra("target",pkg).putExtra("grant",data)
            val overlay=Intent(this,OverlayService::class.java).putExtra("target",pkg)
            for(i in listOf(service,overlay)) if(Build.VERSION.SDK_INT>=26)startForegroundService(i) else startService(i)
            startActivity(game)
        }.onFailure {stopService(Intent(this,CaptureService::class.java));toast(it.message ?: "启动失败")}
    }
    private inner class CropView:View(this@HudActivity){
        private val dst=RectF()
        private val pen=Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
        private var anchorX=0f
        private var anchorY=0f
        private var drag:JSONObject?=null
        override fun onDraw(c:Canvas){
            c.drawColor(ink)
            val b=bitmap ?: return
            val s=min(width.toFloat()/b.width,height.toFloat()/b.height)
            val dx=(width-b.width*s)/2
            val dy=(height-b.height*s)/2
            dst.set(dx,dy,width-dx,height-dy)
            c.drawBitmap(b,null,dst,pen)
            pen.style=Paint.Style.STROKE
            for(k in labels.keys){
                val r=(if(k==region)drag else null) ?: hud.optJSONObject(k) ?: continue
                pen.strokeWidth=if(k==region)4f else 2f
                pen.color=if(k==region)Color.YELLOW else Color.CYAN
                val x=dx+r.getDouble("x").toFloat()*dst.width()
                val y=dy+r.getDouble("y").toFloat()*dst.height()
                c.drawRect(x,y,x+r.getDouble("width").toFloat()*dst.width(),y+r.getDouble("height").toFloat()*dst.height(),pen)
            }
        }
        override fun onTouchEvent(e:MotionEvent):Boolean{
            val b=bitmap ?: return false
            if(busy || dst.isEmpty)return false
            val x=(e.x-dst.left)/dst.width()
            val y=(e.y-dst.top)/dst.height()
            when(e.actionMasked){
                MotionEvent.ACTION_DOWN->{
                    if(!dst.contains(e.x,e.y))return false
                    parent.requestDisallowInterceptTouchEvent(true)
                    anchorX=x;anchorY=y
                }
                MotionEvent.ACTION_MOVE,MotionEvent.ACTION_UP->{
                    drag=runCatching{HudBox.region(anchorX,anchorY,x,y).also{HudBox.pixels(it,b.width,b.height)}}.getOrNull()
                    if(e.actionMasked==MotionEvent.ACTION_UP){
                        parent.requestDisallowInterceptTouchEvent(false)
                        drag?.let{hud.put(region,it)}
                        drag=null;refresh()
                    }
                }
                MotionEvent.ACTION_CANCEL->{drag=null;parent.requestDisallowInterceptTouchEvent(false)}
            }
            invalidate()
            return true
        }
    }
}
