package io.flowmap.app

import org.json.JSONArray
import org.json.JSONObject
import java.util.Locale

/** No Android APIs here so the editor's persisted data can be tested on the JVM. */
object Weapons {
    val axes = listOf("x" to "水平 X", "y" to "垂直 Y", "recoil_multiplier" to "压枪",
        "hip_multiplier" to "不开镜", "ads_multiplier" to "开镜")
    fun unit() = JSONObject().apply { axes.forEach { put(it.first, 1.0) } }
    fun entry(id: String, name: String) = JSONObject().put("id", id).put("name", name)
        .put("enabled", true).put("sensitivity", unit())
    fun fresh(pkg: String) = JSONObject().put("version", 1).put("package", pkg)
        .put("enabled", false).put("hotkeys", JSONObject().put("previous",65).put("next",66)
            .put("reset",67).put("ads",273).put("toggle_ads",false))
        .put("weapons", JSONArray().apply {
            listOf("M416","AKM","M762","UMP45").forEach { put(entry(it.lowercase(Locale.ROOT), it)) }
        })
    fun list(data: JSONObject): List<JSONObject> {
        val rows = data.getJSONArray("weapons")
        return (0 until rows.length()).map { rows.getJSONObject(it) }
    }
    fun keyName(k: Int) = when (k) {
        0 -> "未绑定"
        in 59..68 -> "F${k-58}"
        87 -> "F11"
        88 -> "F12"
        in 2..10 -> (k-1).toString()
        11 -> "0"
        272 -> "鼠标左键"
        273 -> "鼠标右键"
        274 -> "鼠标中键"
        768 -> "滚轮上"
        769 -> "滚轮下"
        else -> "扫描码 $k"
    }
    fun validate(data: JSONObject) {
        val keys = mutableMapOf<Int,String>()
        fun checkKey(key: Int, name: String) {
            if (key==0) return
            require(key in 1..799 && key!=68) { "扫描码需在 1–799 内，F10 保留给映射开关" }
            require(keys[key]==null) { "${keyName(key)} 已分配给「${keys[key]}」，请更换「$name」" }
            keys[key]=name
        }
        val h = data.getJSONObject("hotkeys")
        checkKey(h.optInt("previous"),"上一把")
        checkKey(h.optInt("next"),"下一把")
        checkKey(h.optInt("reset"),"恢复全局")
        checkKey(h.optInt("ads"),"开镜")
        val names=mutableSetOf<String>()
        list(data).forEach {
            val name=it.getString("name").trim()
            require(name.length in 1..24 && names.add(name.lowercase(Locale.ROOT))) { "枪械名称需为 1–24 个字符，且不能重复" }
            checkKey(it.optInt("manual_key"),name)
        }
    }
    fun clearInvalidInitial(data: JSONObject) {
        if (list(data).none { it.optBoolean("enabled") && it.getString("id")==data.optString("initial") })
            data.remove("initial")
    }
}
