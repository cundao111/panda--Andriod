package io.flowmap.app

import android.app.Activity

class ShizukuActivation(private val activity: Activity) {
    fun shizuku() = activity.toast("Android 6 兼容版支持电脑 ADB 和 Root，请使用这两种激活方式。")
    fun dispose() = Unit
}
