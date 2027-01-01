package io.flowmap.app

import org.json.JSONObject
import kotlin.math.roundToInt

/** Pixel conversion mirrors Frame.crop, including rounding the endpoints. */
object HudBox {
    fun region(x:Float,y:Float,u:Float,v:Float):JSONObject {
        val l=minOf(x,u).coerceIn(0f,1f)
        val t=minOf(y,v).coerceIn(0f,1f)
        val w=maxOf(x,u).coerceIn(0f,1f)-l
        val h=maxOf(y,v).coerceIn(0f,1f)-t
        require(w>0 && h>0)
        return JSONObject().put("x",l.toDouble()).put("y",t.toDouble())
            .put("width",w.toDouble()).put("height",h.toDouble())
    }
    fun pixels(r:JSONObject,w:Int,h:Int):IntArray {
        val x=r.getDouble("x").toFloat()
        val y=r.getDouble("y").toFloat()
        val right=x+r.getDouble("width").toFloat()
        val bottom=y+r.getDouble("height").toFloat()
        require(x>=0 && y>=0 && right<=1 && bottom<=1)
        val a=intArrayOf((x*w).roundToInt(),(y*h).roundToInt(),(right*w).roundToInt(),(bottom*h).roundToInt())
        require(a[2]-a[0]>=8 && a[3]-a[1]>=8) { "区域过小，请放大选区" }
        return a
    }
    fun scaled(w:Int,h:Int):Pair<Int,Int> {
        require(w>0 && h>0)
        val scale=minOf(1.0,1920.0/maxOf(w,h))
        return maxOf(1,(scale*w).roundToInt()) to maxOf(1,(scale*h).roundToInt())
    }
}

/** Single-thread ticket scheduling. A revision changes on a key edge or accepted observation. */
class HudPlan(private val interval:Long) {
    var session=0L
        private set
    var revision=-1L
        private set
    private var expected=-1L
    private var candidate:String?=null
    private var last=""
    private var candidateAt=0L
    fun reset() {
        session=0; revision=-1; expected=-1; candidate=null; last=""
    }
    // Null means no changes to an already scheduled capture.
    fun update(s:Long,r:Long,wait:Long):Long? {
        if (s==session && r==revision) return null
        val ack=s==session && r==expected && wait==0L
        if (!ack) last=""
        session=s; revision=r; expected=-1; candidate=null
        return if(ack) interval else wait.coerceIn(0L,2000L)+5
    }
    // A new weapon requires two matching fresh frames. Unknown falls back immediately.
    fun decide(id:String,slot:Int,now:Long):String? {
        val key=if(slot in 1..2 && id.isNotEmpty()) "$slot/$id" else ""
        if(key.isNotEmpty() && key!=last && candidate==null) {
            candidate=key;candidateAt=now;return null
        }
        last=when {
            candidate!=null && (candidate!=key || now-candidateAt !in 1L..400L) -> ""
            else -> key
        }
        candidate=null
        expected=revision+1
        return if(last.isEmpty()) "" else id
    }
}
