package io.flowmap.app

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.view.View
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.BatteryManager

class Reticle(context:Context, private val style:Int,color:Int):View(context){
    private val brush=Paint(Paint.ANTI_ALIAS_FLAG).apply { this.color=color;strokeCap=Paint.Cap.ROUND }
    override fun onDraw(canvas:Canvas) {
        val r=width/2f
        canvas.translate(r,r)
        brush.strokeWidth=(r*.115f).coerceAtLeast(2f)
        if(style in listOf(1,2,3))canvas.drawCircle(0f,0f,r*.12f,brush.apply{this.style=Paint.Style.FILL})
        if(style==2||style==4)canvas.drawCircle(0f,0f,r*.72f,brush.apply{this.style=Paint.Style.STROKE})
        if(style!=1&&style!=2){
            repeat(4){
                canvas.drawLine(if(style==0)0f else r*.32f,0f,r*.88f,0f,brush)
                canvas.rotate(90f)
            }
        }
    }
}

fun Context.telemetry():String{
    val percent=getSystemService(BatteryManager::class.java).getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY)
    val cm=getSystemService(ConnectivityManager::class.java)
    val caps=cm.getNetworkCapabilities(cm.activeNetwork)
    val network=when{
        caps==null->"离线"
        caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)->"Wi-Fi"
        caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)->"蜂窝"
        else->"已联网"
    }
    val peak=Channel.status?.optLong("peak_us")?:0
    val eventCount=Channel.status?.optLong("events")?:0
    val fps=if(CanvasActivity.visible)"画布 ${CanvasActivity.canvasFps} FPS" else Channel.status?.optInt("fps",0)?.takeIf{it>0}?.let{"游戏 $it FPS"} ?: "游戏 FPS —"
    return " $fps  ·  电量 $percent%  ·  $network  ·  输入 $eventCount  ·  峰值 $peak μs "
}
