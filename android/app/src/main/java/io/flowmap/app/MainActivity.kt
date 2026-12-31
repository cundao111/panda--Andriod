package io.flowmap.app

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.net.Uri
import android.os.*
import android.provider.Settings
import android.text.InputType
import android.view.*
import android.widget.*
import org.json.JSONObject

class MainActivity : Activity() {
    private lateinit var store: Store
    private lateinit var activation: Activation
    private lateinit var status: TextView
    private lateinit var devices: TextView
    private lateinit var shortcuts: LinearLayout
    private var editing = ""
    private val handler = Handler(Looper.getMainLooper())
    private val refresh = object : Runnable {
        override fun run() {
            val info = Channel.status
            status.text = if (info == null) "未激活  ·  选择连接方式" else
                "守护端在线  ·  " + info.optString("backend") + if (info.optBoolean("enabled")) "  ·  映射中" else "  ·  待命"
            val inputs = InputDevice.getDeviceIds().map { InputDevice.getDevice(it) }.filterNotNull()
                .filter { !it.isVirtual && (it.supportsSource(InputDevice.SOURCE_MOUSE) ||
                    it.supportsSource(InputDevice.SOURCE_GAMEPAD) || it.keyboardType == InputDevice.KEYBOARD_TYPE_ALPHABETIC) }
            devices.text = listOfNotNull(
                inputs.joinToString("  /  ") { it.name }.ifBlank { "未识别到键鼠或手柄" },
                info?.let { "可读外设 ${it.optInt("devices")}   权限受限节点 ${it.optInt("denied")}   输入 ${it.optLong("events")}" },
                Channel.issue.takeIf { it.isNotEmpty() }
            ).joinToString("\n")
            handler.postDelayed(this, 900)
        }
    }

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        System.loadLibrary("mappingd")
        store = Store(this)
        activation = Activation(this)
        editing = saved?.getString("editing").orEmpty()
        val body = stack().apply { setPadding(dp(18), dp(18), dp(18), dp(30)) }
        val scroll = ScrollView(this).apply { setBackgroundColor(paper); addView(body) }
        scroll.setOnApplyWindowInsetsListener { v, inset ->
            v.setPadding(0, inset.systemWindowInsetTop, 0, inset.systemWindowInsetBottom)
            inset
        }
        setContentView(scroll)
        fun card(): LinearLayout {
            val panel = stack().apply { background = round(Color.WHITE); setPadding(dp(16), dp(10), dp(16), dp(16)) }
            body.item(panel, 14)
            return panel
        }
        body.item(label("FLOWMAP     /     流键", 14, sea, true))
        body.item(label("我的映射", 30, ink, true), 0)
        status = label("", 18, ink, true)
        devices = label("", 13, muted)
        card().apply {
            item(status); item(devices, 0)
            row(btn("激活与连接", true) { activate() }, btn("系统权限") { permissions() })
            row(btn("蓝牙设置") { settings(Settings.ACTION_BLUETOOTH_SETTINGS) },
                btn("关闭守护端") { stopMapping(); Channel.stop() })
        }
        body.item(label("游戏与布局", 19, ink, true), 20)
        shortcuts = stack()
        body.item(shortcuts, 0)
        body.row(btn("＋ 添加游戏", true) { addGame() }, btn("测试画布") { launch(packageName) })
        card().apply {
            item(label("使用提示", 16, ink, true))
            item(label("先激活，再授权悬浮窗和使用情况访问。进入游戏后轻触浮球编辑键位，长按浮球暂停。F10 可切换映射。", 14, muted))
            row(btn("测试布局") { manage(packageName) }, btn("结束映射") { stopMapping() })
        }
        Channel.show()
        if (store.prefs.getBoolean("rootAuto", false) && Channel.status == null) {
            handler.postDelayed({ if (Channel.status == null && !isFinishing) activation.root(false) }, 1200)
        }
    }
    override fun onSaveInstanceState(out: Bundle) { out.putString("editing", editing); super.onSaveInstanceState(out) }
    override fun onResume() { super.onResume(); games(); handler.post(refresh) }
    override fun onPause() { handler.removeCallbacks(refresh); super.onPause() }
    override fun onDestroy() { handler.removeCallbacksAndMessages(null); activation.dispose(); super.onDestroy() }

    private fun games() {
        shortcuts.removeAllViews()
        if (store.games.isEmpty()) shortcuts.item(label("添加已安装的游戏，为每个游戏单独保存布局。", 14, muted))
        store.games.sorted().forEach { pkg ->
            val info = runCatching { packageManager.getApplicationInfo(pkg, 0) }.getOrNull()
            val row = LinearLayout(this).apply {
                gravity = Gravity.CENTER_VERTICAL
                background = round(Color.WHITE)
                setPadding(dp(12), dp(12), dp(12), dp(12))
            }
            if (info != null) row.addView(ImageView(this).apply { setImageDrawable(info.loadIcon(packageManager)) }, dp(40), dp(40))
            val title = info?.loadLabel(packageManager)?.toString() ?: pkg
            row.addView(label("  $title\n  布局 ${store.slot(pkg)+1}", 14, ink, true).apply {
                setOnClickListener { manage(pkg) }
            }, LinearLayout.LayoutParams(0, -2, 1f))
            row.addView(btn("管理") { manage(pkg) })
            row.addView(btn("启动", true) { launch(pkg) })
            shortcuts.item(row)
        }
    }
    private fun addGame() {
        val intent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
        val apps = packageManager.queryIntentActivities(intent, 0)
            .filter { it.activityInfo.packageName != packageName }.distinctBy { it.activityInfo.packageName }
            .sortedBy { it.loadLabel(packageManager).toString() }
        AlertDialog.Builder(this).setTitle("添加已安装应用")
            .setItems(apps.map { it.loadLabel(packageManager) }.toTypedArray()) { _, i ->
                store.games = store.games + apps[i].activityInfo.packageName
                games()
            }.show()
    }
    private fun stopMapping() {
        stopService(Intent(this, OverlayService::class.java))
        Channel.load(null)
    }
    private fun launch(pkg: String) {
        val intent = if (pkg == packageName) Intent(this, CanvasActivity::class.java)
            else packageManager.getLaunchIntentForPackage(pkg)
        if (intent == null) { toast("应用已移除或无法启动"); return }
        if (!Settings.canDrawOverlays(this) || (pkg != packageName && !usageAllowed())) {
            if (pkg == packageName) { toast("当前只测试真实触控，启用悬浮窗后可测试映射"); startActivity(intent) }
            else permissions()
            return
        }
        val overlay = Intent(this, OverlayService::class.java).putExtra("target", pkg)
        if (Build.VERSION.SDK_INT >= 26) startForegroundService(overlay) else startService(overlay)
        startActivity(intent)
    }

    private fun settings(action: String, uri: Uri? = null) {
        runCatching { startActivity(Intent(action, uri)) }.onFailure { toast("请在系统设置中手动打开") }
    }
    private fun permissions() {
        val overlay = if (Settings.canDrawOverlays(this)) "已开" else "未开"
        val stats = if (usageAllowed()) "已开" else "未开"
        AlertDialog.Builder(this).setTitle("系统权限")
            .setItems(arrayOf("悬浮窗 · $overlay", "使用情况访问 · $stats", "通知权限", "电池优化设置")) { _, i ->
                when (i) {
                    0 -> settings(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:$packageName"))
                    1 -> settings(Settings.ACTION_USAGE_ACCESS_SETTINGS)
                    2 -> if (Build.VERSION.SDK_INT >= 33) requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 83)
                        else toast("当前系统无需单独申请通知权限")
                    3 -> settings(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)
                }
            }.show()
    }
    private fun activate() {
        val auto = store.prefs.getBoolean("rootAuto", false)
        AlertDialog.Builder(this).setTitle("选择激活方式")
            .setItems(arrayOf("Shizuku 授权", "无线调试 · Android 11+", "电脑 USB / 无线 ADB",
                "Root · 框架注入", "Root · uinput", "启动时请求 Root · " + if (auto) "已开" else "未开")) { _, i ->
                when (i) {
                    0 -> activation.shizuku()
                    1 -> AlertDialog.Builder(this).setTitle("无线调试")
                        .setMessage("请在开发者选项开启无线调试。在 Shizuku 中完成配对并启动服务，再回到流键选择 Shizuku 授权。也可用电脑运行配对脚本。")
                        .setPositiveButton("开发者选项") { _, _ -> settings(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS) }
                        .setNeutralButton("打开 Shizuku") { _, _ ->
                            val launch = packageManager.getLaunchIntentForPackage("moe.shizuku.privileged.api")
                            if (launch != null) startActivity(launch) else toast("尚未安装 Shizuku")
                        }.show()
                    2 -> AlertDialog.Builder(this).setTitle("电脑激活")
                        .setMessage("安装 Android platform-tools 和 Python 3.9+。开启 USB 调试并允许电脑连接，运行源码包中的 python3 scripts/activate.py。无线模式参见 README。")
                        .setPositiveButton("知道了", null).show()
                    3, 4 -> activation.root(i == 4)
                    5 -> { store.prefs.edit().putBoolean("rootAuto", !auto).apply(); toast(if (auto) "已关闭" else "下次打开应用时请求 Root") }
                }
            }.show()
    }
    private fun manage(pkg: String) {
        editing = pkg
        val entries = mutableListOf("切换到下一套布局", "编辑 JSON", "导入并替换", "导出当前布局", "恢复上次保存", "恢复默认键位")
        if (pkg != packageName) entries.add("从列表移除")
        AlertDialog.Builder(this).setTitle("布局 ${store.slot(pkg)+1} / 3")
            .setItems(entries.toTypedArray()) { _, i ->
                runCatching {
                    when (i) {
                        0 -> { store.switch(pkg); games(); manage(pkg) }
                        1 -> editJson(pkg, store.read(pkg).toString(2))
                        2 -> startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*").addCategory(Intent.CATEGORY_OPENABLE), 10)
                        3 -> startActivityForResult(Intent(Intent.ACTION_CREATE_DOCUMENT).setType("application/json")
                            .putExtra(Intent.EXTRA_TITLE, "$pkg-${store.slot(pkg)+1}.json"), 11)
                        4 -> { store.restore(pkg); toast("已恢复") }
                        5 -> { store.save(pkg, Layouts.fresh(pkg)); toast("已恢复默认，可撤销") }
                        6 -> { store.games = store.games - pkg; games() }
                    }
                }.onFailure { toast(it.message ?: "操作失败") }
            }.show()
    }
    private fun editJson(pkg: String, text: String) {
        val editor = EditText(this).apply {
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            textSize = 13f
            setText(text)
        }
        val dialog = AlertDialog.Builder(this).setTitle("校验并替换布局 ${store.slot(pkg)+1}")
            .setView(editor).setNegativeButton("取消", null).setPositiveButton("保存", null).show()
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
            runCatching {
                store.save(pkg, JSONObject(editor.text.toString()))
                toast("已保存，原布局已备份")
                dialog.dismiss()
            }.onFailure { toast(it.message ?: "无效配置") }
        }
    }
    @Deprecated("Document picker callback")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        super.onActivityResult(request, result, data)
        if (result != RESULT_OK) return
        val uri = data?.data ?: return
        runCatching {
            if (request == 10) {
                val text = requireNotNull(contentResolver.openInputStream(uri)).bufferedReader().use { reader ->
                    val buf = CharArray(262145)
                    var used = 0
                    while (used < buf.size) {
                        val n = reader.read(buf, used, buf.size-used)
                        if (n < 0) break
                        used += n
                    }
                    require(used < buf.size) { "文件超过 256 KiB" }
                    String(buf, 0, used)
                }
                editJson(editing, text)
            } else if (request == 11) {
                requireNotNull(contentResolver.openOutputStream(uri, "wt")).bufferedWriter().use { it.write(store.read(editing).toString(2)) }
                toast("已导出")
            }
        }.onFailure { toast(it.message ?: "文件读写失败") }
    }
}
