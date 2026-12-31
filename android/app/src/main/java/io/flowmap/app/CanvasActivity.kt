package io.flowmap.app

import android.app.Activity
import android.content.Context
import android.graphics.*
import android.os.Bundle
import android.view.MotionEvent
import android.view.View

class CanvasActivity : Activity() {
    companion object { var visible = false; var canvasFps=0 }
    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        setContentView(Pad(this))
    }
    override fun onResume() { super.onResume(); visible = true }
    override fun onPause() { visible = false; super.onPause() }

    private class Pad(ctx: Context) : View(ctx) {
        private val pen = Paint(Paint.ANTI_ALIAS_FLAG)
        private val traces = Array(32) { Path() }
        private val points = mutableMapOf<Int, PointF>()
        private var hits = 0
        private var scan = ""
        private var axes = ""
        private var start = 0L
        private var frames = 0
        override fun onGenericMotionEvent(event:MotionEvent):Boolean {
            if(!event.isFromSource(android.view.InputDevice.SOURCE_JOYSTICK))return super.onGenericMotionEvent(event)
            axes="L %.2f %.2f    R %.2f %.2f    LT %.2f   RT %.2f".format(
                event.getAxisValue(MotionEvent.AXIS_X),event.getAxisValue(MotionEvent.AXIS_Y),
                event.getAxisValue(MotionEvent.AXIS_Z),event.getAxisValue(MotionEvent.AXIS_RZ),
                event.getAxisValue(MotionEvent.AXIS_LTRIGGER),event.getAxisValue(MotionEvent.AXIS_RTRIGGER))
            return true
        }
        override fun onTouchEvent(event: MotionEvent): Boolean {
            val act = event.actionMasked
            if (act == MotionEvent.ACTION_DOWN) { points.clear(); traces.forEach { it.reset() } }
            for (i in 0 until event.pointerCount) {
                val id = event.getPointerId(i)
                if (id !in traces.indices) continue
                val x = event.getX(i)
                val y = event.getY(i)
                if (id !in points) { hits++; traces[id].moveTo(x, y) } else traces[id].lineTo(x, y)
                points[id] = PointF(x, y)
            }
            if (act == MotionEvent.ACTION_CANCEL) points.clear()
            if (act == MotionEvent.ACTION_POINTER_UP || act == MotionEvent.ACTION_UP) points.remove(event.getPointerId(event.actionIndex))
            invalidate()
            return true
        }
        override fun onKeyDown(code: Int, event: android.view.KeyEvent): Boolean {
            if (code == android.view.KeyEvent.KEYCODE_BACK) return super.onKeyDown(code, event)
            scan = "扫描码 ${event.scanCode}"
            invalidate()
            return true
        }
        init { isFocusableInTouchMode = true; requestFocus() }
        override fun onDraw(c: Canvas) {
            val now=android.os.SystemClock.uptimeMillis()
            if(start==0L||now-start>2000){start=now;frames=0;canvasFps=0}
            frames++
            if(now-start>=1000){
                canvasFps=(frames*1000L/(now-start)).toInt()
                frames=0;start=now
            }
            postInvalidateOnAnimation()
            c.drawColor(ink)
            val step = context.dp(40)
            pen.color = Color.rgb(38, 69, 75)
            for (x in 0..width step step) c.drawLine(x.toFloat(), 0f, x.toFloat(), height.toFloat(), pen)
            for (y in 0..height step step) c.drawLine(0f, y.toFloat(), width.toFloat(), y.toFloat(), pen)
            pen.color = mint
            pen.textSize = context.dp(18).toFloat()
            c.drawText("触控测试    活动 ${points.size}    累计 $hits    $scan", 32f, context.dp(68).toFloat(), pen)
            pen.textSize = context.dp(13).toFloat()
            c.drawText("使用真实触摸或已映射按键。返回键退出。", 32f, context.dp(98).toFloat(), pen)
            c.drawText("画布 $canvasFps FPS   守护端处理峰值 ${Channel.status?.optLong("peak_us")?:0} μs",32f,context.dp(121).toFloat(),pen)
            c.drawText(axes,32f,context.dp(144).toFloat(),pen)
            pen.strokeWidth = 6f
            pen.style = Paint.Style.STROKE
            traces.forEach { c.drawPath(it, pen) }
            pen.style = Paint.Style.FILL
            points.forEach { (id, p) ->
                c.drawCircle(p.x, p.y, context.dp(14).toFloat(), pen)
                c.drawText("#$id  ${p.x.toInt()}, ${p.y.toInt()}", p.x+20, p.y-24, pen)
            }
        }
    }
}
