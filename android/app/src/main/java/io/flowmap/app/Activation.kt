package io.flowmap.app

import android.app.Activity
import android.os.Process

class Activation(private val activity: Activity) {
    private val service = ShizukuActivation(activity)
    fun shizuku() = service.shizuku()
    fun dispose() = service.dispose()

    fun root(kernel: Boolean) {
        val app = activity.applicationInfo
        val uid = Process.myUid()
        val executable = if (Process.is64Bit()) "app_process64" else "app_process32"
        val command = if (kernel) {
            "'${app.nativeLibraryDir}/libflowdaemon.so' $uid"
        } else {
            "env CLASSPATH='${app.sourceDir}' $executable /system/bin io.flowmap.app.Bridge $uid '${app.nativeLibraryDir}/libmappingd.so'"
        }
        kotlin.concurrent.thread {
            runCatching {
                val result = ProcessBuilder("su", "-c", "exec $command").redirectErrorStream(true).start()
                result.inputStream.use { it.copyTo(object : java.io.OutputStream() { override fun write(b: Int) {} }) }
                check(result.waitFor() == 0)
            }.onFailure { activity.runOnUiThread { activity.toast("Root 未授权、服务已在线或设备不允许启动") } }
        }
    }
}
