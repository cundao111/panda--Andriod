package io.flowmap.app

import android.app.Activity
import android.app.AlertDialog
import android.text.InputType
import android.widget.*
import org.json.JSONArray
import org.json.JSONObject
import java.io.InputStream

internal const val COLLECTION_LIMIT=4*1024*1024
private const val FORMAT="flowmap.collection.1"

internal fun InputStream.layoutText():String=use { input ->
    val buf=ByteArray(16384)
    val bytes=java.io.ByteArrayOutputStream()
    while(true){
        val n=input.read(buf)
        if(n<0) break
        require(bytes.size()+n<=COLLECTION_LIMIT){"配置文件超过 4 MiB"}
        bytes.write(buf,0,n)
    }
    bytes.toString("UTF-8").removePrefix("\uFEFF")
}

internal fun Store.snapshot(pkg:String):JSONObject {
    val targets=if(pkg.isEmpty()) (games + "io.flowmap.app").sorted() else listOf(pkg)
    val entries=JSONArray()
    var total=0
    var size=0
    for(target in targets){
        val ids=slots(target)
        val modes=JSONArray()
        for(id in ids){
            val data=prefs.getString("profile:$target:$id",null)?:Layouts.fresh(target).toString()
            size+=data.toByteArray().size
            require(++total<=256 && size<=COLLECTION_LIMIT){"备份过大，请分别备份每个游戏"}
            modes.put(JSONObject().put("name",name(target,id)).put("profile",JSONObject(data)))
        }
        entries.put(JSONObject().put("package",target).put("active",ids.indexOf(slot(target))).put("layouts",modes))
    }
    val result=JSONObject().put("format",FORMAT).put("packages",entries)
    require(result.toString().toByteArray().size<=COLLECTION_LIMIT){"备份超过 4 MiB，请分别备份"}
    return result
}

internal fun uniqueTitle(wanted:String,names:Set<String>):String{
    if(wanted !in names)return wanted
    val prefix=wanted.take(24).dropLastWhile{it.isHighSurrogate()}
    var suffix=1
    while("$prefix ($suffix)" in names)suffix++
    return "$prefix ($suffix)"
}

// One-game uploads replace only that package. A complete backup is an explicit snapshot.
internal fun mergeForUpload(local:JSONObject,remote:JSONObject?,only:String):JSONObject{
    if(remote==null || only.isEmpty())return local
    val groups=local.getJSONArray("packages")
    require(groups.length()==1 && groups.getJSONObject(0).getString("package")==only)
    val output=JSONArray().put(groups.getJSONObject(0))
    val others=remote.getJSONArray("packages")
    for(i in 0 until others.length()){
        val item=others.getJSONObject(i)
        if(item.getString("package")!=only)output.put(item)
    }
    val result=JSONObject().put("format",FORMAT).put("packages",output)
    require(result.toString().toByteArray().size<=COLLECTION_LIMIT){"合并后超过备份大小限制"}
    return result
}

internal fun writeCondition(exists:Boolean,tag:String?):Pair<String,String>{
    if(!exists)return "If-None-Match" to "*"
    require(tag!=null && tag.length>=2 && tag.startsWith('"') && tag.endsWith('"') &&
        tag.substring(1,tag.lastIndex).all{it.code>=33 && it!='"' && it.code!=127}){
        "服务器未提供强 ETag，无法安全覆盖。请使用新目录或系统网盘。"
    }
    return "If-Match" to tag
}

internal data class CopyPlan(val packages:List<Group>){
    data class Mode(val name:String,val data:String,val count:Int)
    data class Group(val pkg:String,val active:Int,val modes:List<Mode>)
    fun describe():String=packages.joinToString("\n\n"){group->
        group.pkg+"\n"+group.modes.mapIndexed{i,m->
            (if(i==group.active)"● " else "  ")+m.name+" · "+m.count+" 键"
        }.joinToString("\n")
    }
    fun applyTo(store:Store){
        // One validated transaction. Existing layouts and previous backups are untouched.
        val edit=store.prefs.edit()
        val games=store.games.toMutableSet()
        for(group in packages){
            val pkg=group.pkg
            val ids=store.slots(pkg).toMutableList()
            val names=ids.map{store.name(pkg,it)}.toMutableSet()
            var next=ids.maxOrNull()?:0
            for((i,mode) in group.modes.withIndex()){
                val title=uniqueTitle(mode.name,names)
                names.add(title)
                val id=++next
                ids.add(id)
                edit.putString("name:$pkg:$id",title).putString("profile:$pkg:$id",mode.data)
                if(i==group.active) edit.putInt("slot:$pkg",id)
            }
            edit.putString("ids:$pkg",ids.joinToString(","))
            if(pkg!="io.flowmap.app")games.add(pkg)
        }
        check(edit.putStringSet("games",games).commit()){"写入失败，请检查本机存储空间"}
    }
    companion object{
        fun checkFile(data:JSONObject,only:String,validator:(String)->String?={Bridge.validate(it)}):CopyPlan{
            require(data.optString("format")==FORMAT){"不支持的备份版本"}
            val seen=mutableSetOf<String>()
            val groups=data.getJSONArray("packages")
            require(groups.length() in 1..256){"游戏数量超出范围"}
            val results=mutableListOf<Group>()
            var total=0
            for(i in 0 until groups.length()){
                val g=groups.getJSONObject(i)
                val pkg=g.getString("package")
                require(seen.add(pkg)){"备份包含重复包名"}
                if(only.isNotEmpty() && only!=pkg)continue
                val list=g.getJSONArray("layouts")
                require(list.length() in 1..256 && total+list.length()<=256){"布局数量超出范围"}
                total+=list.length()
                val active=g.getInt("active")
                require(active in 0 until list.length()){"默认布局不存在"}
                val modes=(0 until list.length()).map{j->
                    val item=list.getJSONObject(j)
                    val name=item.getString("name").trim()
                    require(name.isNotBlank() && name.length<=32 && name.none{it.isISOControl()}){"布局名称无效"}
                    val profile=item.getJSONObject("profile")
                    require(profile.getString("package")==pkg){"包名不一致"}
                    val raw=profile.toString()
                    val issue=requireNotNull(validator(raw))
                    require(issue.isEmpty()){"$name · $issue"}
                    Mode(name,raw,profile.getJSONArray("bindings").length())
                }
                results.add(Group(pkg,active,modes))
            }
            require(results.isNotEmpty()){"备份里没有 $only 的配置"}
            return CopyPlan(results)
        }
    }
}

internal fun Activity.previewLayouts(data:JSONObject,only:String,after:()->Unit,legacy:Boolean=false){
    val plan=CopyPlan.checkFile(data,only)
    val intro=if(legacy) buildString{
        append("按 5.9 明文格式转换，跳过 ${data.optInt("skipped")} 项。请核对动作、坐标和灵敏度。原版外观与专有参数不会覆盖本机设置。\n")
        val notes=data.getJSONArray("notes")
        for(i in 0 until notes.length())append("\n• "+notes.getString(i))
        if(data.optInt("warnings")>notes.length())append("\n另有 ${data.optInt("warnings")-notes.length()} 条提示")
        append("\n\n")
    }else ""
    val keys=if(legacy) buildString {
        for(g in plan.packages)for(mode in g.modes){
            val list=JSONObject(mode.data).getJSONArray("bindings")
            append("\n\n${mode.name}")
            for(i in 0 until minOf(32,list.length())){
                val b=list.getJSONObject(i)
                val at=b.getJSONObject("at")
                append("\n${b.getInt("key")}  ${Layouts.title(b)}  ·  %.1f%%, %.1f%%".format(100*at.getDouble("x"),100*at.getDouble("y")))
            }
            if(list.length()>32)append("\n…另有 ${list.length()-32} 键")
        }
    } else ""
    AlertDialog.Builder(this).setTitle(if(legacy)"转换预览" else "恢复预览")
        .setMessage(intro+plan.describe()+keys+"\n\n另存为新布局并选中 ● 标记的布局，保留现有布局。同名时添加序号。")
        .setNegativeButton("取消",null).setPositiveButton("导入副本"){_,_->
            runCatching{plan.applyTo(Store(this));toast("已导入副本");after()}
                .onFailure{toast(it.message?:"导入失败")}
        }.show()
}

internal fun Activity.openLayoutText(text:String,target:String,after:()->Unit,single:(String)->Unit){
    require(text.toByteArray().size<=COLLECTION_LIMIT){"文件超过 4 MiB"}
    val src=text.trim().removePrefix("\uFEFF")
    val data=JSONObject(src)
    if(data.optString("format")==FORMAT){previewLayouts(data,target,after);return}
    if(data.has("bindings")){single(src);return}
    require(data.has("modeList")||data.has("keyList")){"没有发现键位列表，请选用导出的明文 JSON"}
    val pkg=target.ifBlank{data.optString("pkgName").ifBlank{data.optString("packageName")}}
    require(pkg.isNotBlank()){"配置无包名，请在对应游戏的管理菜单导入"}
    val box=stack().apply{setPadding(dp(20),dp(8),dp(20),dp(12))}
    box.item(label(pkg,14,sea,true))
    box.item(label("优先识别键名。数字键码默认按 Android 解析，按键有误可改选 Linux。归一化坐标无需填写分辨率。",14,muted))
    val scan=CheckBox(this).apply{this.text="数字键码使用 Linux 扫描码"}
    box.item(scan)
    fun dimension(name:String,title:String,default:Int)=EditText(this).apply{
        hint=title;inputType=InputType.TYPE_CLASS_NUMBER
        setText(data.optInt(name,default).toString())
    }
    box.item(label("原布局宽度和高度（像素）",13,muted))
    val width=dimension("width","宽",2400)
    val height=dimension("height","高",1080)
    box.row(width,height)
    // A numeric action ID alone does not identify the semantics of a legacy control.
    val categories=linkedMapOf<String,MutableList<JSONObject>>()
    val modes=data.optJSONArray("modeList")?:JSONArray().put(data)
    require(modes.length() in 1..64){"模式数量超出范围"}
    for(i in 0 until modes.length()){
        val list=modes.getJSONObject(i).optJSONArray("keyList")?:continue
        require(list.length()<=128){"每套最多 128 个绑定"}
        for(j in 0 until list.length()){
            val b=list.getJSONObject(j)
            if((b.optJSONArray("path")?.length()?:0)>0 || (b.optJSONArray("commands")?.length()?:0)>0)continue
            val id=b.optString("type").toIntOrNull()?:continue
            categories.getOrPut(id.toString()){mutableListOf()}.add(b)
        }
    }
    val choices=linkedMapOf("" to "自动判断并提示","hold" to "按住","tap" to "点按","repeat" to "连点",
        "compass" to "WASD 轮盘","sight" to "鼠标视角","fire" to "开火","order" to "顺序点击",
        "freelook" to "自由观察","cursor" to "临时光标","joystickleft" to "左摇杆","joystickright" to "右摇杆",
        "cast" to "施法（含取消位置）","bag" to "背包 / 地图","offcar" to "下车","mousemove" to "右键移动")
    val assign=mutableListOf<()->Unit>()
    if(categories.isNotEmpty())box.item(label("如已知原动作，可按编号指定类型。宏和路径会优先自动转换。",13,sea))
    for((id,items)in categories.entries.take(32)){
        val sample=items.take(4).joinToString("、"){it.optString("keyName").ifBlank{it.optString("keyCode")}.take(12)}
        box.item(label("编号 $id · ${items.size} 项  $sample",13))
        val choose=Spinner(this).apply{adapter=ArrayAdapter(this@openLayoutText,android.R.layout.simple_spinner_dropdown_item,choices.values.toList())}
        box.item(choose)
        val originals=items.map{it.opt("specialClass")}
        assign.add{
            val kind=choices.keys.elementAt(choose.selectedItemPosition)
            for((j,b)in items.withIndex()){
                if(kind.isNotEmpty())b.put("specialClass",kind) else b.put("specialClass",originals[j])
            }
        }
    }
    val dialog=AlertDialog.Builder(this).setTitle("导入原版配置").setView(ScrollView(this).apply{addView(box)})
        .setNegativeButton("取消",null).setPositiveButton("转换预览",null).show()
    dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener{
        runCatching{
            val w=width.text.toString().toInt();val h=height.text.toString().toInt()
            require(w in 2..16384 && h in 2..16384){"请核对宽度和高度"}
            for(update in assign)update()
            val json=data.put("width",w).put("height",h).toString()
            val result=JSONObject(requireNotNull(Bridge.convertLegacy(json,pkg,if(scan.isChecked)1 else 0,w,h)))
            require(!result.has("error")){result.optString("error")}
            previewLayouts(result,pkg,{dialog.dismiss();after()},true)
        }.onFailure{toast(it.message?:"转换失败")}
    }
}
