package io.flowmap.app

import android.app.AppOpsManager
import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Process
import android.view.Gravity
import android.view.View
import android.widget.*
import org.json.JSONArray
import org.json.JSONObject

val ink = Color.rgb(18, 45, 51)
val sea = Color.rgb(15, 105, 93)
val mint = Color.rgb(202, 246, 228)
val paper = Color.rgb(242, 246, 244)
val muted = Color.rgb(85, 109, 110)
fun Context.dp(value: Int) = (value * resources.displayMetrics.density + .5f).toInt()
fun Context.toast(text: String) = Toast.makeText(this, text, Toast.LENGTH_LONG).show()
fun Context.round(color: Int, radius: Int = 18) = GradientDrawable().apply {
    setColor(color)
    cornerRadius = dp(radius).toFloat()
}
fun Context.label(value: String, size: Int = 15, color: Int = ink, bold: Boolean = false) = TextView(this).apply {
    text = value
    textSize = size.toFloat()
    setTextColor(color)
    if (bold) typeface = Typeface.DEFAULT_BOLD
    gravity = Gravity.CENTER_VERTICAL
    setPadding(0, dp(6), 0, dp(6))
}
fun Context.btn(title: String, primary: Boolean = false, action: () -> Unit) = Button(this).apply {
    text = title
    textSize = 14f
    isAllCaps = false
    minWidth = 0
    minimumWidth = 0
    minHeight = dp(44)
    minimumHeight = dp(44)
    setPadding(dp(12), dp(6), dp(12), dp(6))
    background = round(if (primary) sea else mint, 13)
    setTextColor(if (primary) Color.WHITE else ink)
    setOnClickListener { action() }
}
fun Context.stack() = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
fun LinearLayout.item(v: View, gap: Int = 7) {
    addView(v, LinearLayout.LayoutParams(-1, -2).apply { topMargin = context.dp(gap) })
}
fun LinearLayout.row(vararg views: View) {
    val line = LinearLayout(context).apply { gravity = Gravity.CENTER_VERTICAL }
    views.forEachIndexed { i, view ->
        line.addView(view, LinearLayout.LayoutParams(0, -2, 1f).apply { if (i != 0) marginStart = context.dp(6) })
    }
    item(line)
}
fun Context.usageAllowed(): Boolean {
    val ops = getSystemService(Context.APP_OPS_SERVICE) as AppOpsManager
    @Suppress("DEPRECATION")
    return ops.checkOpNoThrow(AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), packageName) == AppOpsManager.MODE_ALLOWED
}

object Layouts {
    val kinds = listOf("hold", "tap", "repeat", "pad", "sight", "fire", "cursor", "cast", "macro", "stick", "swipe", "zoom_in", "zoom_out", "double","order","look","menu","hero","exit_vehicle")
    val titles = listOf("按住", "点按", "连点", "方向轮盘", "鼠标视角", "开火", "临时光标", "定向施法", "宏", "手柄摇杆", "向上滑动", "双指放大", "双指缩小", "双击","顺序点击","自由观察","背包 / 地图","右键移动","下车并恢复视角")
    fun title(b: JSONObject): String {
        val name = b.getJSONObject("action").getString("type")
        return titles.getOrNull(kinds.indexOf(name)) ?: name
    }
    fun point(x: Double, y: Double) = JSONObject().put("x", x).put("y", y)
    fun binding(type: String, key: Int, x: Double, y: Double): JSONObject {
        val at = point(x, y)
        val a = JSONObject().put("type", type)
        when (type) {
            "order" -> a.put("points",JSONArray().put(at).put(point((x+.1).coerceAtMost(1.0),y))).put("ms",45).put("interval",90).put("all",true)
            "look" -> a.put("radius",.2).put("ring",false)
            "hero" -> a.put("radius",.13)
            "tap" -> a.put("ms", 45)
            "repeat" -> a.put("ms", 35).put("interval", 55)
            "pad" -> a.put("keys", JSONArray(listOf(key, 30, 31, 32))).put("radius", 0.12)
            "stick" -> a.put("axis", 0).put("dead", 0.12).put("radius", 0.12)
            "sight" -> a.put("sx", 1.0).put("sy", 1.0).put("radius", 0.18)
                .put("dead", 0.0).put("smooth", 0.0).put("accel", 0.0).put("idle", 150)
            "fire" -> a.put("recoil", JSONArray())
            "cast" -> a.put("cancel", 1).put("target", point(0.88, 0.21)).put("radius", 0.12)
            "swipe", "zoom_in", "zoom_out", "double" -> {
                fun pos(dx:Double,dy:Double=0.0)=point((x+dx).coerceIn(0.0,1.0),(y+dy).coerceIn(0.0,1.0))
                fun down(id:Int,pt:JSONObject) = JSONObject().put("op","down").put("finger",id).put("at",pt)
                fun up(id:Int) = JSONObject().put("op","up").put("finger",id)
                fun delay(ms:Int)=JSONObject().put("op","wait").put("ms",ms)
                val steps=JSONArray()
                when(type) {
                    "swipe" -> steps.put(down(0,at)).put(JSONObject().put("op","slide").put("finger",0)
                        .put("to",pos(0.0,-0.22)).put("ms",180)).put(up(0))
                    "double" -> steps.put(down(0,at)).put(delay(45)).put(up(0)).put(delay(75))
                        .put(down(0,pos(0.0))).put(delay(45)).put(up(0))
                    else -> {
                        val from=if(type=="zoom_in")0.035 else 0.15
                        val to=if(type=="zoom_in")0.15 else 0.035
                        steps.put(down(0,pos(-from))).put(down(1,pos(from)))
                            .put(JSONObject().put("op","pair_slide").put("first",0).put("second",1)
                                .put("to",pos(-to)).put("other",pos(to)).put("ms",220))
                            .put(up(1)).put(up(0))
                    }
                }
                a.put("type","macro").put("steps",steps)
            }
            "macro" -> a.put("steps", JSONArray()
                .put(JSONObject().put("op", "down").put("finger", 0).put("at", at))
                .put(JSONObject().put("op", "wait").put("ms", 80))
                .put(JSONObject().put("op", "up").put("finger", 0)))
        }
        return JSONObject().put("key", key).put("at", at).put("action", a)
    }
    fun fresh(pkg: String) = JSONObject().put("version", 1).put("package", pkg)
        .put("width", 2400).put("height", 1080).put("rotation", 0)
        .put("bindings", JSONArray()
            .put(binding("pad", 17, .19, .73))
            .put(binding("sight", 41, .68, .44))
            .put(binding("fire", 272, .84, .73))
            .put(binding("hold", 57, .92, .53)))
}

class Store(context: Context) {
    val prefs = context.getSharedPreferences("flowmap", Context.MODE_PRIVATE)
    var games: Set<String>
        get() = prefs.getStringSet("games", emptySet()).orEmpty().toSet()
        set(v) { prefs.edit().putStringSet("games", v).apply() }
    fun slot(pkg: String) = prefs.getInt("slot:$pkg", 0)
    fun slots(pkg:String) = prefs.getString("ids:$pkg","0,1,2")!!.split(",").map { it.toInt() }
    fun name(pkg:String,id:Int=slot(pkg))=prefs.getString("name:$pkg:$id","布局 ${id+1}")!!
    fun select(pkg:String,id:Int) { require(id in slots(pkg));prefs.edit().putInt("slot:$pkg",id).apply() }
    fun switch(pkg:String) {
        val ids=slots(pkg)
        select(pkg,ids[(ids.indexOf(slot(pkg))+1)%ids.size])
    }
    fun edit(pkg:String,name:String,copy:Boolean,rename:Boolean) {
        val ids=slots(pkg)
        require(name.isNotBlank() && name.length<=32){"名称需为 1–32 个字符"}
        require(ids.none { this.name(pkg,it)==name && (!rename || it!=slot(pkg)) }){"布局名称已存在"}
        val n=if(rename)slot(pkg) else (ids.maxOrNull()?:0)+1
        val edit=prefs.edit().putString("name:$pkg:$n",name)
        if(!rename){
            edit.putString("ids:$pkg",(ids+n).joinToString(",")).putInt("slot:$pkg",n)
            if(copy) {
                edit.putString("profile:$pkg:$n",read(pkg).toString())
                edit.putString("weapons:$pkg:$n",prefs.getString("weapons:$pkg:${slot(pkg)}",null))
            }
        }
        edit.apply()
    }
    fun delete(pkg:String){
        val ids=slots(pkg)-slot(pkg)
        require(ids.isNotEmpty()){"至少保留一套布局"}
        prefs.edit().putString("ids:$pkg",ids.joinToString(",")).putInt("slot:$pkg",ids.first())
            .remove("name:$pkg:${slot(pkg)}").remove(id(pkg)).remove("backup:"+id(pkg)).remove("weapons:$pkg:${slot(pkg)}").apply()
    }
    private fun id(pkg: String) = "profile:$pkg:" + slot(pkg)
    fun read(pkg: String) = prefs.getString(id(pkg), null)?.let { JSONObject(it) } ?: Layouts.fresh(pkg)
    fun weapons(pkg:String,n:Int=slot(pkg)) = prefs.getString("weapons:$pkg:$n",null)?.let { JSONObject(it) } ?: Weapons.fresh(pkg)
    fun save(pkg: String, data: JSONObject) {
        require(data.getString("package") == pkg) { "包名不一致" }
        val value = data.toString()
        val issue = requireNotNull(Bridge.validate(value))
        require(issue.isEmpty()) { issue }
        val key = id(pkg)
        prefs.edit().putString("backup:$key", read(pkg).toString()).putString(key, value).apply()
    }
    fun restore(pkg: String) {
        val text = requireNotNull(prefs.getString("backup:" + id(pkg), null)) { "还没有备份" }
        save(pkg, JSONObject(text))
    }
}
