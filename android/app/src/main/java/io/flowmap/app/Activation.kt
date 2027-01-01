package io.flowmap.app

import android.app.Activity
import android.content.ComponentName
import android.content.ServiceConnection
import android.content.pm.PackageManager
import android.os.IBinder
import android.os.Process
import rikka.shizuku.Shizuku

class Activation(private val activity: Activity) {
    private val connection = object : ServiceConnection {
        override fun onServiceConnected(name: ComponentName, binder: IBinder) {
            runCatching { ILauncher.Stub.asInterface(binder).start() }
                .onFailure { activity.toast("Shizuku 启动失败，请检查服务版本与授权") }
            Channel.show()
        }
        override fun onServiceDisconnected(name: ComponentName) { Channel.load(null) }
    }
    private val callback = Shizuku.OnRequestPermissionResultListener { request, result ->
        if (request == 210 && result == PackageManager.PERMISSION_GRANTED) shizuku()
    }
    init { Shizuku.addRequestPermissionResultListener(callback) }
    fun dispose() { Shizuku.removeRequestPermissionResultListener(callback) }

    fun shizuku() {
        runCatching {
            if (!Shizuku.pingBinder()) {
                activity.toast("请先在 Shizuku 中通过无线调试或电脑启动服务")
                return
            }
            if (Shizuku.checkSelfPermission() != PackageManager.PERMISSION_GRANTED) {
                Shizuku.requestPermission(210)
                return
            }
            val args = Shizuku.UserServiceArgs(ComponentName(activity, MappingUserService::class.java))
                .processNameSuffix("mapping").daemon(false).version(3)
            Shizuku.bindUserService(args, connection)
        }.onFailure { activity.toast("需要 Shizuku 13 或更高版本及授权") }
    }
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
