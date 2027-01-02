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
class HudPlan(private val interval:Long,private val ttl:Long=2500L) {
    private var stable=0
    private var blanks=0
    private var confirmedAt=0L
    private var next=interval
    val pending get()=candidate!=null
    fun discardCandidate(){candidate=null}
    // Image timestamps and elapsedRealtime may have different time origins.
    // Compare deltas within each clock. Zero denotes an unavailable image clock.
    private var candidateNs=0L
    fun fresh(now:Long,imageNs:Long=0L):Boolean {
        if(candidate==null) return true
        return now-candidateAt>=32 &&
            (candidateNs<=0 || imageNs<=0 || imageNs-candidateNs>=32_000_000L)
    }

    var session=0L
        private set
    var revision=-1L
        private set
    private var expected=-1L
    private var candidate:String?=null
    private var last=""
    private var candidateAt=0L
    fun reset() {
        stable=0; blanks=0; confirmedAt=0; next=interval; session=0; revision=-1; expected=-1; candidate=null; last=""
    }
    // Null means no changes to an already scheduled capture.
    fun update(s:Long,r:Long,wait:Long,now:Long=confirmedAt):Long? {
        if (s==session && r==revision) return null
        val ack=s==session && r==expected && wait==0L
        if (!ack) {last="";stable=0;blanks=0;next=interval}
        session=s; revision=r; expected=-1; candidate=null
        if(!ack) return wait.coerceIn(0L,2000L)+5
        if(last.isEmpty()) return next
        // A slow acknowledgement consumes part of the lifetime of this observation.
        // Keep an acquisition margin without turning a late reply into a busy loop.
        val elapsed=(now-confirmedAt).coerceAtLeast(0L)
        val budget=ttl-elapsed-minOf(600L,ttl/4)
        return minOf(next,budget.coerceAtLeast(100L))
    }
    // A new weapon requires two matching fresh frames. Unknown falls back immediately.
    fun decide(id:String,slot:Int,now:Long,imageNs:Long=0L):String? {
        val key=if(slot in 1..2 && id.isNotEmpty()) "$slot/$id" else ""
        if(now-confirmedAt>=ttl){last="";stable=0}
        val previous=last
        if(key.isNotEmpty() && key!=last && candidate==null) {
            candidate=key;candidateAt=now;candidateNs=imageNs;return null
        }
        if(candidate!=null && key==candidate && now-candidateAt<=400 && !fresh(now,imageNs)) return null
        last=when {
            candidate!=null && (candidate!=key || now-candidateAt !in 1L..400L) -> ""
            else -> key
        }
        candidate=null
        if(last.isEmpty()){
            stable=0
            blanks++
            next=when(blanks){
                1->minOf(240L,interval)
                2,3->interval
                else->maxOf(interval,3000L)
            }
        }else{
            confirmedAt=now
            stable=if(previous==last)stable+1 else 1
            blanks=0
            // Keep time for acquisition, IPC and an independent TTL fallback.
            next=if(stable>=3) maxOf(interval,minOf(ttl-600L,interval+400L)) else interval
        }
        expected=revision+1
        return if(last.isEmpty()) "" else id
    }
}

/** Bounded aggregate diagnostics. No images, key events or weapon history. */
class HudMetrics {
    var connectedMs=0L
    var attachments=0L
    var timeouts=0L
    var frames=0L
        private set
    private var decisions=0L
    private var unknown=0L
    private val match=LongArray(401)
    private val latency=LongArray(1001)
    fun sample(ms:Double){
        frames++
        match[kotlin.math.ceil(ms*20).toInt().coerceIn(0,400)]++
    }
    fun decision(id:String,elapsed:Long){
        decisions++
        if(id.isEmpty())unknown++
        latency[elapsed.coerceIn(0L,1000L).toInt()]++
    }
    private fun p99(h:LongArray,n:Long):Int {
        var sum=0L
        for(i in h.indices){
            sum+=h[i]
            if(sum*100>=n*99)return i
        }
        return h.lastIndex
    }
    fun summary():String{
        val m=p99(match,frames)
        val t=p99(latency,decisions)
        val a=if(m==400)"≥19.95" else (m/20.0).toString()
        val b=if(t==1000)"≥1000" else t.toString()
        return "输出连接 $attachments 次 · 累计 $connectedMs ms\n匹配 $frames 帧 · 超时 $timeouts 次\n判定 $decisions 次 · 回退 $unknown 次\n匹配 P99 约 $a ms\n取样到判定 P99 约 $b ms\n含确认等待，不含触发前等待、IPC 回包和游戏渲染。回退次数无法表示准确率。"
    }
}
