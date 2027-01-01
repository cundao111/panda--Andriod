package io.flowmap.app

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.os.Bundle
import android.text.InputType
import android.util.Base64
import android.widget.*
import org.json.JSONObject
import java.io.IOException
import java.net.URL
import javax.net.ssl.HttpsURLConnection

/** Manual transfers only. Each account chooses its own HTTPS folder. */
private class Vault(folder:String,account:String,pass:String){
    private val endpoint:URL
    private val auth:String
    init{
        val url=URL(folder.trim().trimEnd('/')+"/")
        require(url.protocol=="https" && url.host.isNotBlank() && url.userInfo==null && url.ref==null && url.query==null){"使用 HTTPS 目录地址，账号和密码请单独填写"}
        require(account.isNotBlank() && ':' !in account && pass.isNotEmpty()){"请填写账号与应用专用密码"}
        endpoint=URL(url,"flowmap-layouts-v1.json")
        auth="Basic "+Base64.encodeToString("$account:$pass".toByteArray(),Base64.NO_WRAP)
    }
    private fun connection()=(endpoint.openConnection() as HttpsURLConnection).apply{
        instanceFollowRedirects=false
        useCaches=false
        connectTimeout=8000
        readTimeout=15000
        setRequestProperty("Authorization",auth)
        setRequestProperty("Accept","application/json")
    }
    data class Remote(val content:JSONObject, val etag:String?)
    private fun failed(code:Int):Nothing=throw IOException(when(code){
        401,403->"登录或授权失败，请检查应用专用密码及读写权限"
        409->"请先在网盘中创建该目录"
        412,428->"云端已有新版本，请重新读取后再操作"
        in 300..399->"不跟随重定向，请使用最终的 HTTPS WebDAV 地址"
        else->"WebDAV 请求失败（HTTP $code）"
    })
    fun fetch():Remote?{
        val c=connection()
        try{
            return when(val code=c.responseCode){
                200->Remote(JSONObject(c.inputStream.layoutText()),c.getHeaderField("ETag"))
                404->null
                else->failed(code)
            }
        }finally{c.disconnect()}
    }
    fun upload(data:ByteArray,previous:Remote?){
        val c=connection()
        try{
            if(previous==null)c.setRequestProperty("If-None-Match","*")
            else {
                val tag=previous.etag
                require(tag!=null && tag.startsWith('"') && tag.endsWith('"') && !tag.contains('\n') && !tag.contains('\r')){"服务器未提供强 ETag，无法安全覆盖。请使用新目录或系统网盘。"}
                c.setRequestProperty("If-Match",tag)
            }
            c.requestMethod="PUT"
            c.doOutput=true
            c.setRequestProperty("Content-Type","application/json; charset=utf-8")
            c.setFixedLengthStreamingMode(data.size)
            c.outputStream.use{it.write(data)}
            val status=c.responseCode
            if(status !in listOf(200,201,204))failed(status)
        }finally{c.disconnect()}
        check(fetch()?.content?.toString()==String(data,Charsets.UTF_8)){"写入后内容未通过复核，请重新从云端读取"}
    }
}

class CloudActivity:Activity(){
    private lateinit var store:Store
    private lateinit var info:TextView
    private lateinit var folder:EditText
    private lateinit var account:EditText
    private lateinit var password:EditText
    private lateinit var target:String
    private var busy=false
    private val worker=java.util.concurrent.Executors.newSingleThreadExecutor()
    override fun onCreate(state:Bundle?){
        super.onCreate(state)
        System.loadLibrary("mappingd")
        target=intent.getStringExtra("target").orEmpty()
        store=Store(this)
        val box=stack().apply{setPadding(dp(20),dp(48),dp(20),dp(50))}
        setContentView(ScrollView(this).apply{setBackgroundColor(paper);addView(box)})
        box.item(label("云端配置",27,ink,true))
        box.item(label(target.ifEmpty{"全部游戏与测试画布"}+"  ·  所有命名布局",15,sea,true))
        box.item(label("手动备份键位、宏和布局内参数，不含激活凭据、光标图片或设备校准。JSON 含应用包名和操作设置，请只选择自己的存储空间。",14,muted))
        box.item(label("系统网盘或文件",18,ink,true),18)
        box.item(label("在系统文件选择器中选择已登录的网盘或本机目录。可跨设备恢复。",14,muted))
        box.row(btn("备份到…",true){picker(true)},btn("从文件恢复"){picker(false)})
        box.item(label("个人 WebDAV",18,ink,true),18)
        box.item(label("使用已有的私人 HTTPS 目录，文件名为 flowmap-layouts-v1.json。上传前会读取旧版本并确认。账号和密码不保存。",14,muted))
        folder=EditText(this).apply{hint="https://主机/我的网盘/布局/";setSingleLine();setText(store.prefs.getString("davFolder",""))}
        account=EditText(this).apply{hint="账号";setSingleLine();isSaveEnabled=false}
        password=EditText(this).apply{
            hint="应用专用密码";isSaveEnabled=false;setSingleLine()
            inputType=InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
        }
        box.item(folder);box.item(account);box.item(password)
        box.row(btn("读取并预览",true){remote(false)},btn("上传备份"){remote(true)})
        info=label("未传输",14,sea,true);box.item(info)
        box.item(btn("清除连接信息"){folder.text.clear();password.text.clear();account.text.clear();store.prefs.edit().remove("davFolder").apply();info.text="已清除"})
        box.item(btn("返回"){finish()})
    }
    private fun picker(write:Boolean){
        if(busy)return
        runCatching{
            val pick=Intent(if(write) Intent.ACTION_CREATE_DOCUMENT else Intent.ACTION_OPEN_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE).setType(if(write)"application/json" else "*/*")
            if(write)pick.putExtra(Intent.EXTRA_TITLE,"FlowMap-${System.currentTimeMillis()}.json")
            startActivityForResult(pick,if(write)41 else 42)
        }.onFailure{toast("系统未提供可用文件选择器")}
    }
    private fun <T> transfer(message:String,work:()->T,done:(T)->Unit){
        if(busy)return
        busy=true;info.text=message
        worker.execute{
            val result=runCatching{work()}
            runOnUiThread {
                if(!isFinishing&&!isDestroyed){
                    busy=false
                    runCatching{done(result.getOrThrow())}.onFailure{
                        info.text=it.message?.take(160)?:"处理失败，请检查配置与网络"
                    }
                }
            }
        }
    }
    private fun preview(value:JSONObject){
        info.text="已读取，请核对内容"
        previewLayouts(value,target,{info.text="已导入新布局，原布局仍在"})
    }
    @Deprecated("Document picker callback")
    override fun onActivityResult(request:Int,result:Int,data:Intent?){
        super.onActivityResult(request,result,data)
        if(result!=RESULT_OK)return
        val uri=data?.data?:return
        if(request==41) transfer("正在写入…",{
            val backup=store.snapshot(target)
            CopyPlan.checkFile(backup,target)
            requireNotNull(contentResolver.openOutputStream(uri,"wt")).bufferedWriter().use{it.write(backup.toString())}
        }){info.text="文件已写入，网盘上传状态请在提供方确认"}
        if(request==42)transfer("正在读取…",{
            JSONObject(requireNotNull(contentResolver.openInputStream(uri)).layoutText())
        },::preview)
    }
    private fun remote(upload:Boolean){
        if(busy)return
        runCatching {
            val address=folder.text.toString().trim()
            val vault=Vault(address,account.text.toString(),password.text.toString())
            transfer("正在读取云端版本…",{vault.fetch()}){old->
                store.prefs.edit().putString("davFolder",address).apply()
                if(!upload){
                    preview(requireNotNull(old){"此目录中暂无备份"}.content)
                }else{
                    val local=store.snapshot(target)
                    val summary=CopyPlan.checkFile(local,target).describe()
                    val prior=old?.let{CopyPlan.checkFile(it.content,"").describe()}?:"尚无备份"
                    info.text="等待确认"
                    AlertDialog.Builder(this).setTitle("将本机布局备份到云端？")
                        .setMessage("位置  $address\n\n本机\n$summary\n\n将替换整个云端文件\n$prior\n\n若要保留其他备份，请使用不同目录。")
                        .setNegativeButton("取消",null).setPositiveButton("确认上传"){_,_->
                            transfer("上传并复核…",{vault.upload(local.toString().toByteArray(),old)}){info.text="上传完成，已重新读取并核对"}
                        }.show()
                }
            }
        }.onFailure{info.text=it.message?:"请检查连接信息"}
    }
    override fun onDestroy(){worker.shutdownNow();super.onDestroy()}
}
