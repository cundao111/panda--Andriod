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
            item(label("先激活，再授权悬浮窗和使用情况访问。从「枪械」进入武器栏校准，授权启动自动识别。进入游戏后轻触浮球打开菜单，长按暂停。F10 可切换映射。", 14, muted))
            row(btn("测试布局") { manage(packageName) }, btn("结束映射") { stopMapping() })
        }
        body.row(btn("手柄校准"){startActivity(Intent(this,CalibrationActivity::class.java))},
            btn("光标管理"){startActivity(Intent(this,CursorActivity::class.java))})
        body.item(btn("云端配置 · 备份与恢复"){startActivity(Intent(this,CloudActivity::class.java))})
        val installed=packageManager.getPackageInfo(packageName,0).versionName.orEmpty()
        body.item(label("FlowMap    $installed    ·    Android 7+",12,muted))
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
            row.addView(label("  $title\n  ${store.name(pkg)}", 14, ink, true).apply {
                setOnClickListener { manage(pkg) }
            }, LinearLayout.LayoutParams(0, -2, 1f))
            row.addView(btn("枪械") { startActivity(Intent(this,WeaponActivity::class.java).putExtra("target",pkg)) })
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
        stopService(Intent(this, CaptureService::class.java))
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
                    1 -> if (Build.VERSION.SDK_INT>=30) startActivity(Intent(this,PairActivity::class.java)) else toast("无线配对需要 Android 11 及以上")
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
        val entries = mutableListOf("选择布局", "编辑 JSON", "导入 JSON / 原版配置", "导出当前布局", "恢复上次保存", "恢复默认键位","新建布局","复制布局","重命名","删除当前布局","从剪贴板导入","分享配置","此游戏云端配置","枪械与灵敏度")
        if (pkg != packageName) entries.add("从列表移除")
        AlertDialog.Builder(this).setTitle(store.name(pkg)+"    ·    共 ${store.slots(pkg).size} 套")
            .setItems(entries.toTypedArray()) { _, i ->
                runCatching {
                    when (i) {
                        0 -> {
                            val ids=store.slots(pkg)
                            AlertDialog.Builder(this).setTitle("选择布局")
                                .setSingleChoiceItems(ids.map{store.name(pkg,it)}.toTypedArray(),ids.indexOf(store.slot(pkg))) { d,n ->
                                    store.select(pkg,ids[n]);d.dismiss();games()
                                }.show()
                        }
                        1 -> editJson(pkg, store.read(pkg).toString(2))
                        2 -> startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*").addCategory(Intent.CATEGORY_OPENABLE), 10)
                        3 -> startActivityForResult(Intent(Intent.ACTION_CREATE_DOCUMENT).setType("application/json")
                            .putExtra(Intent.EXTRA_TITLE, "$pkg-${store.slot(pkg)+1}.json"), 11)
                        4 -> { store.restore(pkg); toast("已恢复") }
                        5 -> { store.save(pkg, Layouts.fresh(pkg)); toast("已恢复默认，可撤销") }
                        6,7,8 -> {
                            val name=EditText(this).apply { setSingleLine(); if(i!=6)setText(store.name(pkg)+if(i==7)" 副本" else "") }
                            AlertDialog.Builder(this).setTitle(entries[i]).setView(name).setPositiveButton("确定"){_,_->
                                runCatching {store.edit(pkg,name.text.toString().trim(),i==7,i==8);games()}
                                    .onFailure{toast(it.message?:"操作失败")}
                            }.setNegativeButton("取消",null).show()
                        }
                        9 -> AlertDialog.Builder(this).setMessage("确认删除「${store.name(pkg)}」？")
                            .setPositiveButton("删除"){_,_->runCatching{store.delete(pkg);games()}.onFailure{toast(it.message?:"无法删除")}}
                            .setNegativeButton("取消",null).show()
                        10 -> {
                            val text=getSystemService(android.content.ClipboardManager::class.java).primaryClip?.getItemAt(0)?.text?.toString()
                            require(!text.isNullOrBlank() && text.length<=COLLECTION_LIMIT){"剪贴板中没有可用的配置"}
                            openLayoutText(text,pkg,::games){editJson(pkg,it)}
                        }
                        11 -> startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain")
                            .putExtra(Intent.EXTRA_TEXT,store.read(pkg).toString()),"分享布局"))
                        12 -> startActivity(Intent(this,CloudActivity::class.java).putExtra("target",pkg))
                        13 -> startActivity(Intent(this,WeaponActivity::class.java).putExtra("target",pkg))
                        14 -> { store.games = store.games - pkg; games() }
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
        val dialog = AlertDialog.Builder(this).setTitle("校验并替换 · ${store.name(pkg)}")
            .setView(editor).setNegativeButton("取消", null).setPositiveButton("保存", null).show()
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
            runCatching {
                val next=JSONObject(editor.text.toString())
                require(next.getString("package")==pkg){"包名不一致"}
                val issue=requireNotNull(Bridge.validate(next.toString()))
                require(issue.isEmpty()){issue}
                fun describe(profile:JSONObject):String {
                    val bindings=profile.getJSONArray("bindings")
                    val counts=(0 until bindings.length()).map{Layouts.title(bindings.getJSONObject(it))}.groupingBy{it}.eachCount()
                    return "${bindings.length()} 个键位  "+counts.entries.joinToString("  "){"${it.key} × ${it.value}"}
                }
                AlertDialog.Builder(this).setTitle("确认替换 · ${store.name(pkg)}")
                    .setMessage("当前   ${describe(store.read(pkg))}\n\n导入   ${describe(next)}\n\n将保留当前布局作为上一次备份。")
                    .setNegativeButton("继续编辑",null)
                    .setPositiveButton("确认替换"){_,_->
                        runCatching{store.save(pkg,next);toast("已保存，原布局已备份");dialog.dismiss()}
                            .onFailure{toast(it.message?:"保存失败")}
                    }.show()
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
                val text = requireNotNull(contentResolver.openInputStream(uri)).layoutText()
                openLayoutText(text,editing,::games){editJson(editing,it)}
            } else if (request == 11) {
                requireNotNull(contentResolver.openOutputStream(uri, "wt")).bufferedWriter().use { it.write(store.read(editing).toString(2)) }
                toast("已导出")
            }
        }.onFailure { toast(it.message ?: "文件读写失败") }
    }
}
