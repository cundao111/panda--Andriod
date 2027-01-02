package io.flowmap.app

import android.content.Intent
import android.app.Activity
import android.app.AlertDialog
import android.graphics.Color
import android.os.Bundle
import android.text.InputType
import android.view.*
import android.widget.*
import org.json.JSONObject
import java.util.Locale
import java.util.UUID
import kotlin.math.roundToInt

class WeaponActivity : Activity() {
    private lateinit var store: Store
    private lateinit var pkg: String
    private lateinit var config: JSONObject
    private lateinit var body: LinearLayout
    private lateinit var scroll: ScrollView
    private var slot = 0
    private var edit: JSONObject? = null
    private var dirty = false
    private val catalog by lazy { Weapons.catalog(requireNotNull(Bridge.builtinWeapons())) }
    private fun choosePreset(){
        val available=catalog.filterKeys { id -> rows.none{it.getString("id")==id} }
        if(available.isEmpty()){toast("已添加全部内置型号");return}
        val choices=available.entries.toList()
        val picked=BooleanArray(choices.size)
        AlertDialog.Builder(this).setTitle("添加内置型号 · 使用默认倍率")
            .setMultiChoiceItems(choices.map{it.value}.toTypedArray(),picked){_,i,value->picked[i]=value}
            .setNegativeButton("取消",null)
            .setPositiveButton("添加并启用特征库"){_,_->
                val chosen=choices.filterIndexed{i,_->picked[i]}.associate{it.key to it.value}
                val count=Weapons.addPresets(config,chosen)
                if(count>0){dirty=true;draw()}
                toast("添加 $count 把，跳过 ${chosen.size-count} 把同名或超出上限的配置")
            }.show()
    }
    private val rows get() = Weapons.list(config)
    private fun card(): LinearLayout = stack().apply {
        setPadding(dp(16),dp(12),dp(16),dp(16))
        background=round(Color.WHITE)
        body.item(this,12)
    }
    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        System.loadLibrary("mappingd")
        pkg=intent.getStringExtra("target") ?: run { finish(); return }
        store=Store(this)
        slot=saved?.getInt("slot") ?: store.slot(pkg)
        config=saved?.getString("data")?.let { JSONObject(it) } ?: store.weapons(pkg,slot)
        edit=saved?.getString("edit")?.let { JSONObject(it) }
        dirty=saved?.getBoolean("dirty") ?: false
        body=stack().apply { setPadding(dp(16),dp(10),dp(16),dp(28)) }
        scroll=ScrollView(this).apply { setBackgroundColor(paper); addView(body) }
        scroll.setOnApplyWindowInsetsListener { v,i ->
            v.setPadding(i.systemWindowInsetLeft,i.systemWindowInsetTop,i.systemWindowInsetRight,i.systemWindowInsetBottom)
            i
        }
        setContentView(scroll)
        draw()
    }
    @Deprecated("Activity results")
    override fun onActivityResult(requestCode:Int,resultCode:Int,data:Intent?) {
        super.onActivityResult(requestCode,resultCode,data)
        if(requestCode==44) {config=store.weapons(pkg,slot);dirty=false;draw()}
    }
    override fun onSaveInstanceState(out: Bundle) {
        out.putString("data",config.toString())
        out.putString("edit",edit?.toString())
        out.putBoolean("dirty",dirty)
        out.putInt("slot",slot)
        super.onSaveInstanceState(out)
    }
    @Deprecated("Activity navigation")
    override fun onBackPressed() {
        if (edit!=null) { edit=null; draw(); return }
        if (!dirty) { finish(); return }
        AlertDialog.Builder(this).setMessage("保存此布局的枪械设置？")
            .setPositiveButton("保存"){_,_-> save(true)}
            .setNegativeButton("放弃"){_,_-> finish()}.setNeutralButton("继续编辑",null).show()
    }
    private fun save(close:Boolean):Boolean {
        return runCatching {
            require(store.slot(pkg)==slot) { "当前布局已变更，请返回后重新进入" }
            Weapons.validate(config)
            val issue = requireNotNull(Bridge.validateWeapons(store.read(pkg).toString(),config.toString()))
            require(issue.isEmpty()) { issue }
            store.prefs.edit().putString("weapons:$pkg:$slot",config.toString()).apply()
            dirty=false
            toast("已保存至「${store.name(pkg)}」，回到游戏后生效")
            if(close) finish() else draw()
            true
        }.getOrElse { toast(it.message ?: "保存失败");false }
    }
    private fun draw() {
        body.removeAllViews()
        scroll.scrollTo(0,0)
        val title=if(pkg==packageName) "测试画布" else runCatching {
            packageManager.getApplicationLabel(packageManager.getApplicationInfo(pkg,0)).toString()
        }.getOrDefault(pkg)
        body.item(label("$title    /    ${store.name(pkg,slot)}",13,sea,true))
        val gun=edit
        if(gun!=null) { editor(gun); return }
        body.item(label("枪械与灵敏度",26,ink,true),0)
        body.row(btn("返回"){onBackPressed()},btn(if(dirty)"保存更改" else "保存并返回",true){save(true)})
        card().apply {
            item(Switch(this@WeaponActivity).apply {
                text="启用枪械灵敏度"; textSize=17f; setTextColor(ink)
                isChecked=config.optBoolean("enabled")
                setOnCheckedChangeListener { _,checked-> config.put("enabled",checked); dirty=true; draw() }
            })
            item(label("切换只改变灵敏度。用浮球或快捷键选择配置，游戏内的切枪和开镜仍由原键位控制。",13,muted))
            val initial=rows.find { it.getString("id")==config.optString("initial") }
            item(btn("进入布局时  ·  "+(initial?.getString("name") ?: "全局灵敏度")) {
                val active=rows.filter { it.optBoolean("enabled") }
                AlertDialog.Builder(this@WeaponActivity).setTitle("启动配置")
                    .setItems((listOf("全局灵敏度")+active.map{it.getString("name")}).toTypedArray()){_,i->
                        if(i==0)config.remove("initial") else config.put("initial",active[i-1].getString("id"))
                        dirty=true; draw()
                    }.show()
            })
            val bindings=store.read(pkg).getJSONArray("bindings")
            val actions=(0 until bindings.length()).map { bindings.getJSONObject(it).getJSONObject("action") }
            if(actions.none { it.optString("type")=="sight" })
                item(label("当前布局缺少鼠标视角，请在键位编辑器添加。",13,Color.rgb(160,76,18)))
            if(actions.none { it.optJSONArray("recoil")?.length()?.let { n-> n>0 }==true })
                item(label("尚未设置开火序列，压枪系数暂不产生效果。",13,muted))
        }
        if(pkg!=packageName) card().apply {
            item(label("自动识别",18,ink,true))
            if(pkg==Weapons.PEACE) {
                item(Switch(this@WeaponActivity).apply {
                    text="内置枪械特征库 · 实验性"
                    isChecked=config.optJSONObject("vision")?.optBoolean("builtin")==true
                    setOnCheckedChangeListener { _,value-> Weapons.enableBuiltin(config,value); dirty=true; draw() }
                })
                item(label("内置 ${catalog.size} 个候选型号，部分仅有跨版本参考。先添加常用型号并启用灵敏度，再框选双槽并录入两种高亮。已匹配内置型号可省去枪形录入，建议先试识别。",13,muted))
                item(btn("从内置库选择型号"){choosePreset()})
            } else item(label("请先框选武器栏并录入枪形与高亮模板。",13,muted))
            item(label("每次启动识别由系统询问屏幕共享权限。",13,muted))
            item(btn("保存并校准武器栏",true){
                if(save(false)) startActivityForResult(Intent(this@WeaponActivity,HudActivity::class.java)
                    .putExtra("target",pkg),44)
            })
        }
        body.item(label("枪械    ${rows.count{it.optBoolean("enabled")}} / ${rows.size} 已启用",17,ink,true),16)
        rows.forEach { w ->
            val s=w.getJSONObject("sensitivity")
            val enabled=w.optBoolean("enabled")
            val tile=card()
            tile.item(label(w.getString("name")+"    ·    "+if(enabled)Weapons.keyName(w.optInt("manual_key")) else "已停用",17,if(enabled)ink else muted,true),0)
            if(pkg==Weapons.PEACE && config.optJSONObject("vision")?.optBoolean("builtin")==true) {
                val model=catalog[w.getString("id")]
                tile.item(label(if(model==null)"自定义模板" else "内置型号 · $model",13,muted),0)
            }
            tile.item(label("X ${factor(s,"x")}    Y ${factor(s,"y")}    压枪 ${factor(s,"recoil_multiplier")}\n不开镜 ${factor(s,"hip_multiplier")}    开镜 ${factor(s,"ads_multiplier")}",14,muted),0)
            tile.row(btn("调节"){edit=JSONObject(w.toString());draw()},btn(if(enabled)"停用" else "启用"){
                w.put("enabled",!enabled); Weapons.clearInvalidInitial(config); dirty=true;draw()
            })
        }
        body.item(btn("＋ 添加枪械"){
            if(rows.size>=128){toast("每套布局最多 128 把");return@btn}
            edit=Weapons.entry(UUID.randomUUID().toString().replace("-",""),"");draw()
        })
        val keys=config.getJSONObject("hotkeys")
        card().apply {
            item(label("手动快捷键",18,ink,true))
            item(label("点按修改，可录入实体按键或填写 Linux 扫描码。F10 固定为映射开关。",13,muted))
            listOf("previous" to "上一把","next" to "下一把","reset" to "恢复全局","ads" to "开镜倍率").forEach { (field,title)->
                item(keyButton(keys,field,title))
            }
            item(Switch(this@WeaponActivity).apply {
                text="点按切换开镜倍率（关闭时按住生效）"
                isChecked=keys.optBoolean("toggle_ads")
                setOnCheckedChangeListener { _,checked->keys.put("toggle_ads",checked);dirty=true }
            })
            item(label("开镜键可与原布局的按住或点按共用。其他快捷键请使用未绑定的按键。",13,muted))
        }
        body.item(btn("保存并返回",true){save(true)},14)
    }

    private fun keyButton(data: JSONObject,field:String,title:String):Button {
        fun caption()="$title    ·    ${Weapons.keyName(data.optInt(field))}"
        lateinit var button:Button
        button=btn(caption()){
            val input=EditText(this).apply {
                inputType=InputType.TYPE_CLASS_NUMBER
                hint="按实体键或输入扫描码"
                if(data.optInt(field)>0)setText(data.optInt(field).toString())
                selectAll()
            }
            val dialog=AlertDialog.Builder(this).setTitle(title).setView(input)
                .setMessage("可手填扫描码。右键 273，滚轮上 768，滚轮下 769。")
                .setPositiveButton("确定",null).setNeutralButton("清除"){_,_->
                    data.remove(field);button.text=caption();if(edit==null)dirty=true
                }.setNegativeButton("取消",null).create()
            dialog.setOnKeyListener { _,code,event->
                if(event.deviceId>0 && event.scanCode>0 && code!=KeyEvent.KEYCODE_BACK){
                    if(event.action==KeyEvent.ACTION_DOWN)input.setText(event.scanCode.toString())
                    true
                }else false
            }
            dialog.show()
            dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                val key=input.text.toString().toIntOrNull()
                if(key==null||key !in 1..799||key==68){input.error="请输入 1–799，F10 不可用";return@setOnClickListener}
                data.put(field,key);button.text=caption();if(edit==null)dirty=true;dialog.dismiss()
            }
        }
        return button
    }

    private fun factor(s:JSONObject,key:String)=String.format(Locale.ROOT,"%.2f×",s.getDouble(key))
    private fun editor(w:JSONObject){
        val id=w.getString("id")
        val index=rows.indexOfFirst { it.getString("id")==id }
        body.item(label(if(index<0)"添加枪械" else "独立灵敏度",24,ink,true))
        val name=EditText(this).apply {
            hint="枪械名称";setSingleLine();setText(w.getString("name"))
            addTextChangedListener(object:android.text.TextWatcher{
                override fun beforeTextChanged(s:CharSequence?,start:Int,count:Int,after:Int){}
                override fun onTextChanged(s:CharSequence?,start:Int,before:Int,count:Int){w.put("name",s.toString())}
                override fun afterTextChanged(s:android.text.Editable?){}
            })
        }
        card().apply { item(name); item(keyButton(w,"manual_key","直接选择")) }
        val values=w.getJSONObject("sensitivity")
        val box=card()
        box.item(label("1.00× 沿用布局原值。开镜与不开镜倍率同时作用于 X 和 Y，压枪只作用于开火序列。",13,muted))
        Weapons.axes.forEach { (field,title)->
            val low=if(field=="recoil_multiplier")0 else 10
            val readout=label("$title    ${factor(values,field)}",16,ink,true)
            val bar=SeekBar(this).apply{
                contentDescription=title
                max=500-low
                progress=(values.getDouble(field)*100).roundToInt()-low
                setOnSeekBarChangeListener(object:SeekBar.OnSeekBarChangeListener{
                    override fun onStartTrackingTouch(b:SeekBar){}
                    override fun onStopTrackingTouch(b:SeekBar){}
                    override fun onProgressChanged(b:SeekBar,p:Int,user:Boolean){
                        values.put(field,(low+p)/100.0)
                        readout.text="$title    ${factor(values,field)}"
                    }
                })
            }
            val controls=LinearLayout(this).apply {
                gravity=Gravity.CENTER_VERTICAL
                addView(readout,LinearLayout.LayoutParams(0,-2,1f))
                for(delta in listOf(-1,1)) {
                    val adjust=btn(if(delta<0)"−" else "＋"){bar.progress+=delta}
                    adjust.contentDescription=title+if(delta<0)"减少 0.01" else "增加 0.01"
                    addView(adjust,LinearLayout.LayoutParams(dp(48),dp(44)).apply{marginStart=dp(6)})
                }
            }
            box.item(controls)
            box.item(bar)
        }
        box.item(btn("全部恢复 1.00×"){w.put("sensitivity",Weapons.unit());draw()})
        body.row(btn("取消"){edit=null;draw()},btn("应用到列表",true){
            w.put("name",name.text.toString().trim())
            val next=JSONObject(config.toString())
            val array=next.getJSONArray("weapons")
            if(index<0)array.put(w) else array.put(index,w)
            runCatching{Weapons.validate(next)}.onSuccess{config=next;dirty=true;edit=null;draw();toast("已更新，请保存布局的枪械设置")}
                .onFailure{toast(it.message?:"请检查参数")}
        })
        if(index>=0)body.item(btn("删除此枪械"){
            AlertDialog.Builder(this).setMessage("删除此枪械及独立参数？").setNegativeButton("取消",null)
                .setPositiveButton("删除"){_,_->
                    config.getJSONArray("weapons").remove(index)
                    Weapons.clearInvalidInitial(config);dirty=true;edit=null;draw()
                }.show()
        })
    }
}
