package io.flowmap.app

import android.content.Context
import android.os.Binder
import android.os.SystemClock
import android.view.InputDevice
import android.view.InputEvent
import android.view.MotionEvent
import java.lang.reflect.Method
import kotlin.system.exitProcess

// Loaded in the app for schema validation, in an authorized process for dispatch.
object Bridge {
    @JvmStatic external fun serve(uid: Int, nativeOutput: Int): Int
    @JvmStatic external fun validate(profile: String): String?
    @JvmStatic external fun validateWeapons(layout:String, weapons:String):String?
    @JvmStatic external fun builtinWeapons():String?
    @JvmStatic external fun prepareHud(json:String,pkg:String,root:String):String?
    @JvmStatic external fun readHud(image:java.nio.ByteBuffer,width:Int,height:Int,stride:Int):String?
    @JvmStatic external fun probeHud(image:java.nio.ByteBuffer,width:Int,height:Int,stride:Int,expected:String):String?
    @JvmStatic external fun clearHud()
    @JvmStatic external fun convertLegacy(raw:String,pkg:String,scan:Int,width:Int,height:Int):String?

    @JvmStatic fun main(args: Array<String>) {
        require(args.size == 2)
        if (android.os.Looper.myLooper() == null) android.os.Looper.prepare()
        System.load(args[1])
        exitProcess(serve(args[0].toInt(), 0))
    }

    private var manager: Any? = null
    private var inject: Method? = null
    private val props = Array(10) { MotionEvent.PointerProperties() }
    private val coords = Array(10) { MotionEvent.PointerCoords() }
    private var count = 0
    private var downTime = 0L

    private fun prepare(): Boolean {
        if (inject != null) return true
        for (name in listOf("android.hardware.input.InputManagerGlobal", "android.hardware.input.InputManager")) {
            runCatching {
                val cls = Class.forName(name)
                manager = cls.getMethod("getInstance").invoke(null) ?: return@runCatching
                inject = cls.getMethod("injectInputEvent", InputEvent::class.java, Integer.TYPE)
                return true
            }
        }
        return false
    }

    private fun submit(action: Int): Boolean {
        val event = MotionEvent.obtain(
            downTime, SystemClock.uptimeMillis(), action, count, props, coords,
            0, 0, 1f, 1f, 0, 0, InputDevice.SOURCE_TOUCHSCREEN, 0
        )
        return try { inject?.invoke(manager, event, 0) == true } finally { event.recycle() }
    }

    @JvmStatic fun touch(op: Int, slot: Int, x: Int, y: Int): Boolean {
        if (op == 3) return prepare()
        if (op == 4) {
            try { if (count > 0) submit(MotionEvent.ACTION_CANCEL) } finally { count = 0 }
            return true
        }
        var index = 0
        while (index < count && props[index].id != slot) index++
        if (op == 0) {
            if (index != count || count == props.size) return false
            if (count == 0) downTime = SystemClock.uptimeMillis()
            props[count].id = slot
            props[count].toolType = MotionEvent.TOOL_TYPE_FINGER
            count++
        } else if (index == count) return false
        coords[index].apply {
            this.x = x.toFloat()
            this.y = y.toFloat()
            pressure = if (op == 2) 0f else 1f
            size = 0.05f
        }
        // A staged MOVE updates this pointer in the shared snapshot only.
        if (op == 5) return true
        val shift = index shl MotionEvent.ACTION_POINTER_INDEX_SHIFT
        val action = when (op) {
            0 -> if (count == 1) MotionEvent.ACTION_DOWN else MotionEvent.ACTION_POINTER_DOWN or shift
            1 -> MotionEvent.ACTION_MOVE
            2 -> if (count == 1) MotionEvent.ACTION_UP else MotionEvent.ACTION_POINTER_UP or shift
            else -> return false
        }
        if (!submit(action)) return false
        if (op == 2) {
            count--
            for (i in index until count) {
                props[i].copyFrom(props[i + 1])
                coords[i].copyFrom(coords[i + 1])
            }
        }
        return true
    }
}

// Shizuku 13 supplies the app package context. No command or file path is accepted over Binder.
class MappingUserService(private val context: Context) : ILauncher.Stub() {
    @Volatile private var running = false
    @Synchronized override fun start() {
        val info = context.applicationInfo
        check(Binder.getCallingUid() == info.uid)
        if (running) return
        System.load(info.nativeLibraryDir + "/libmappingd.so")
        running = true
        kotlin.concurrent.thread(name = "flowmap-service") {
            try { Bridge.serve(info.uid, 0) } finally { running = false }
        }
    }
    override fun destroy() { exitProcess(0) }
}
