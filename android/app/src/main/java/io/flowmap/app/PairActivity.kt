package io.flowmap.app

import android.app.*
import android.content.*
import android.os.Build
import android.os.Bundle
import android.os.Process
import android.provider.Settings
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.text.InputType
import android.widget.EditText
import android.widget.ScrollView
import android.widget.TextView
import io.github.muntashirakon.adb.AbsAdbConnectionManager
import io.github.muntashirakon.adb.android.AdbMdns
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.cert.Certificate
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

/** Local wireless debugging only. The sole command launches this installed APK. */
private class LocalAdb : AbsAdbConnectionManager() {
    private val alias = "flowmap.adb.identity"
    private val keys = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    init {
        if (!keys.containsAlias(alias)) {
            val spec = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN or KeyProperties.PURPOSE_VERIFY)
                .setKeySize(2048)
                .setDigests(KeyProperties.DIGEST_NONE, KeyProperties.DIGEST_SHA1, KeyProperties.DIGEST_SHA256,
                    KeyProperties.DIGEST_SHA384, KeyProperties.DIGEST_SHA512)
                .setSignaturePaddings(KeyProperties.SIGNATURE_PADDING_RSA_PKCS1, KeyProperties.SIGNATURE_PADDING_RSA_PSS)
                .build()
            KeyPairGenerator.getInstance("RSA","AndroidKeyStore").apply {
                initialize(spec)
                generateKeyPair()
            }
        }
        setApi(Build.VERSION.SDK_INT)
        setTimeout(7, TimeUnit.SECONDS)
    }
    override fun getPrivateKey(): PrivateKey = keys.getKey(alias,null) as PrivateKey
    override fun getCertificate(): Certificate = keys.getCertificate(alias)
    override fun getDeviceName() = "FlowMap"

    fun activate(context: Context, port: Int) {
        val online = if (port == 0) connectTls(context, 4500L) else connect("127.0.0.1",port)
        check(online) { "调试连接失败，请确认连接端口" }
        val info=context.applicationInfo
        val executable=if (Process.is64Bit()) "app_process64" else "app_process32"
        val command="nohup env CLASSPATH='${info.sourceDir}' $executable /system/bin io.flowmap.app.Bridge ${info.uid} '${info.nativeLibraryDir}/libmappingd.so' </dev/null >/dev/null 2>&1 & echo ready"
        openStream("shell:$command").use { stream ->
            check(stream.openInputStream().read() != -1) { "启动命令未返回" }
        }
        Channel.show()
    }
}

private object Wireless {
    const val NOTE=91
    val busy = AtomicBoolean()
    @Volatile var pairPort=0
    @Volatile var connectPort=0
    @Volatile var message="等待本机无线调试服务"
    fun note(context: Context, text:String, reply:Boolean) {
        val nm=context.getSystemService(NotificationManager::class.java)
        if (!nm.areNotificationsEnabled()) return
        nm.createNotificationChannel(NotificationChannel("pair","无线调试配对",NotificationManager.IMPORTANCE_HIGH))
        val builder=Notification.Builder(context,"pair").setSmallIcon(R.drawable.ic_flow)
            .setContentTitle("流键 · 无线调试").setContentText(text)
            .setVisibility(Notification.VISIBILITY_SECRET).setTimeoutAfter(180000)
        if (reply) {
            val intent=Intent(context,PairReply::class.java).setAction("io.flowmap.app.PAIR")
            val flags=PendingIntent.FLAG_UPDATE_CURRENT or (if(Build.VERSION.SDK_INT>=31) PendingIntent.FLAG_MUTABLE else 0)
            val pending=PendingIntent.getBroadcast(context,NOTE,intent,flags)
            builder.addAction(Notification.Action.Builder(null as android.graphics.drawable.Icon?,"输入配对码",pending)
                .addRemoteInput(RemoteInput.Builder("pin").setLabel("六位配对码").build()).build())
        }
        nm.notify(NOTE,builder.build())
    }
    fun run(ctx: Context, code:String?, finish:()->Unit={}) {
        if (pairPort !in 1..65535 && code!=null || code!=null && !code.matches(Regex("[0-9]{6}")) ||
            connectPort !in 0..65535) {
            message="请核对配对端口与六位配对码"
            note(ctx,message,true)
            finish()
            return
        }
        if (!busy.compareAndSet(false,true)) { finish();return }
        val pair=pairPort
        val connect=connectPort
        val context=ctx.applicationContext
        kotlin.concurrent.thread(name="flowmap-pair") {
            var paired=code==null
            try {
                message=if(paired)"正在连接" else "正在配对"
                val client=LocalAdb()
                try {
                    if(code!=null) {
                        check(client.pair("127.0.0.1",pair,code))
                        paired=true
                        message="配对成功，正在连接"
                    }
                    client.activate(context,connect)
                } finally { runCatching { client.disconnect() } }
                message="已请求启动，请回首页核对守护端状态"
            } catch (_:Exception) {
                message=if (paired) "未能连接。请填无线调试主页的连接端口，点击重新连接" else "配对失败，请重新打开配对窗口并检查端口、配对码"
            } finally {
                busy.set(false)
                runCatching{note(context,message,!paired)}
                finish()
            }
        }
    }
}

class PairReply:BroadcastReceiver(){
    override fun onReceive(context:Context,intent:Intent){
        if (intent.action!="io.flowmap.app.PAIR") return
        val code=RemoteInput.getResultsFromIntent(intent)?.getCharSequence("pin")?.toString()?.trim() ?: return
        val pending=goAsync()
        Wireless.run(context,code){pending.finish()}
    }
}

class PairActivity:Activity(){
    private val browsers=mutableListOf<AdbMdns>()
    private val handler=android.os.Handler(android.os.Looper.getMainLooper())
    override fun onCreate(saved:Bundle?){
        super.onCreate(saved)
        if(Build.VERSION.SDK_INT<30){finish();return}
        val box=stack().apply { setPadding(dp(22),dp(50),dp(22),dp(45)) }
        setContentView(ScrollView(this).apply { setBackgroundColor(paper);addView(box) })
        box.item(label("无线调试",26,ink,true))
        box.item(label("在同一部手机上开启无线调试。用分屏打开系统配对窗口，或通过通知回复六位码。配对端口与连接端口通常不同。",15,muted))
        fun field(hintText:String)=EditText(this).apply{
            hint=hintText
            inputType=InputType.TYPE_CLASS_NUMBER
            isSaveEnabled=false
            box.item(this)
        }
        val port=field("配对端口 · 可自动发现")
        val pin=field("六位配对码").apply { inputType=InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_VARIATION_PASSWORD }
        val tcp=field("连接端口 · 留空自动发现")
        val state=label("",14,sea,true)
        box.item(state)
        fun submit(pair:Boolean){
            Wireless.pairPort=port.text.toString().toIntOrNull() ?: 0
            Wireless.connectPort=tcp.text.toString().toIntOrNull() ?: 0
            Wireless.run(this, if(pair) pin.text.toString().trim() else null)
            pin.text.clear()
        }
        box.row(btn("配对并激活",true){submit(true)},btn("重新连接"){submit(false)})
        box.item(btn("打开开发者选项"){
            runCatching { startActivity(Intent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS)) }
                .onFailure { toast("请手动进入开发者选项") }
        })
        box.item(btn("启用通知配对"){
            if (Build.VERSION.SDK_INT>=33 && checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS)!=android.content.pm.PackageManager.PERMISSION_GRANTED) {
                requestPermissions(arrayOf(android.Manifest.permission.POST_NOTIFICATIONS),91)
            } else {
                Wireless.pairPort=port.text.toString().toIntOrNull() ?: Wireless.pairPort
                Wireless.connectPort=tcp.text.toString().toIntOrNull() ?: Wireless.connectPort
                Wireless.note(this,"请先在无线调试中打开配对窗口，再回复配对码",true)
            }
        })
        box.item(btn("回到首页"){finish()})
        for (pair in listOf(true,false)) {
            val service=if(pair)AdbMdns.SERVICE_TYPE_TLS_PAIRING else AdbMdns.SERVICE_TYPE_TLS_CONNECT
            val browser=AdbMdns(applicationContext,service){ _,n ->
                if (n in 1..65535) runOnUiThread{
                    if(pair) Wireless.pairPort=n else Wireless.connectPort=n
                    val edit=if(pair)port else tcp
                    if(!edit.hasFocus())edit.setText(n.toString())
                    if(pair && !Wireless.busy.get()) Wireless.note(this,"已发现本机配对端口 $n",true)
                }
            }
            browsers.add(browser)
            runCatching{browser.start()}
        }
        handler.post(object:Runnable{
            override fun run(){state.text=Wireless.message;handler.postDelayed(this,400)}
        })
    }
    override fun onDestroy(){
        handler.removeCallbacksAndMessages(null)
        browsers.forEach{runCatching{it.stop()}}
        getSystemService(NotificationManager::class.java).cancel(Wireless.NOTE)
        super.onDestroy()
    }
}
