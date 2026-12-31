# 流键 FlowMap

面向 Android 的键鼠和手柄映射工程。包名 `io.flowmap.app`。Rust 负责输入、映射、定时宏、触点分配和守护会话，Kotlin 负责 Android 授权、窗口、设置和框架触摸适配。应用启动设备上已安装的游戏，无需复制游戏安装包。

**状态**　0.2.0 测试版，功能和兼容性仍需真机验收。构建产物位于 GitHub Actions 运行页面。本项目不依赖参考应用程序、签名、图标或在线服务。

## 0.2.0 新增功能

| 场景 | 进入方式及使用方法 |
|---|---|
| 手机端配对 | 在首页选择「激活与连接 → 无线调试」，可从通知回复配对码或在分屏窗口填写 |
| 手柄 | 「手柄校准」记录中心和满量程，分别调整 LT、RT 阈值，逐键录入或跳过。按厂商和产品编号保存在本机 |
| FPS 视角 | 编辑视角键，拖画包含中心的范围。快捷设置中配置精瞄键、到边停止、右摇杆双拨转身。开火键可配连发和 50 ms 分段拖动 |
| MOBA | 添加定向施法并指定左摇杆、右摇杆、鼠标或立即释放，设置取消键和取消区。另有右键移动、自由观察、环形选择、背包和下车动作 |
| 连点和移动 | 点按可定时保持，连点可指定次数和随机半径。轮盘可分别录入四向键，步行、快跑与滚轮缩放在快捷设置中指定修饰键 |
| 宏与轨迹 | 编辑工具栏有「手绘轨迹」和「顺序点选」。点宏键可增删、排序和编辑步骤。滑动可调整总时长或保持至松键 |
| 光标 | 首页「光标管理」选择内置箭头、本地图片或不超过 2 MiB 的 HTTPS 图片，轻触预览设置热点。游戏内「快捷设置」启用独立鼠标或右摇杆光标，后者需另设点击键 |
| 布局 | 首页「管理」可增删、复制、重命名、导入、备份、恢复与分享。悬浮窗支持布局切换、对齐辅助线和显隐快捷键 |
| 状态和暂停 | 「显示」设置准星形状、颜色、大小和状态栏。拖动浮球至底部切换暂停。Android 11+ 收到软键盘可见信号时暂停。画布显示自身绘制帧率、摇杆数值和守护端处理峰值 |

## 通过 GitHub 生成 APK

1. 解压源码包，在仓库根目录放置 `Cargo.toml`、`Cargo.lock`、`crates/`、`android/`、`examples/`、`scripts/` 和 `.github/workflows/android.yml`。请上传解压后的内容。macOS Finder 按 Command + Shift + . 显示隐藏文件。使用 GitHub Desktop 添加项目可避免遗漏工作流。
2. 推送到自己的 GitHub 仓库。每次推送分支都会触发 **Actions → FlowMap Android APK**。如果未运行，请核对仓库已开启 Actions，工作流路径位于仓库根目录下。也可在默认分支手动点击 **Run workflow**，首次构建保持签名选项关闭。
3. 等待绿色成功标记，从 **Artifacts** 下载 `FlowMap-Android-运行号` 并解压。安装 `FlowMap-debug.apk`，同目录附带校验文件和电脑激活脚本。工作流会验证签名、压缩包完整性和双 ABI 的四个原生文件。
4. Debug 构建使用构建机自动生成的调试签名。不同运行的调试签名可能不同，无法直接覆盖时请先导出布局。需要长期更新请使用固定的自有发布签名。

工作流使用 [GitHub Artifacts](https://docs.github.com/en/actions/tutorials/store-and-share-data) 交付，默认保留 14 天。没有自动发布 Release 或向外部服务器上传用户数据。

### 可选发布签名

仅在自己的可信仓库配置 Actions Secrets。密钥请自行保管，不放进仓库或聊天。若已有签名文件，请沿用相同签名。

| Secret | 内容 |
|---|---|
| FLOWMAP_KEY_B64 | 自有 JKS 密钥库的单行 Base64 |
| FLOWMAP_STORE_PASS | 密钥库密码 |
| FLOWMAP_KEY_ALIAS | 签名别名 |
| FLOWMAP_KEY_PASS | 私钥密码 |

手动调度工作流并勾选签名选项。签名任务使用临时目录，结束后删除密钥文件。下一次正式发布请递增 `android/app/build.gradle.kts` 内的 versionCode。当前版本为 0.2.0，versionCode 为 2。

## 设备与首次启动

最低 Android 7.0（API 24），支持 ARM64 和 ARMv7，建议先用 ARM64 真机。仅在自己有权操作的设备和允许外设映射的应用上使用。不同系统版本的输入权限、窗口遮挡和 SELinux 策略会影响可用性。

1. 连接 USB OTG 或已配对的蓝牙键鼠、手柄。先打开流键，确认系统识别外设。
2. 选择下列一种授权方式。守护端在线、成功读取外设、实际注入到目标是三个独立条件。
3. 打开悬浮窗权限。使用游戏列表还需使用情况访问授权，以便按前台应用切换或暂停映射。允许通知后可从常驻通知快速结束会话。
4. 先选 **测试画布**。在尚未激活的情况下也能测试手指与键盘扫描码。激活后测试触点与轨迹。
5. 通过 **添加游戏** 选择已安装的应用。点启动进入原应用。轻触浮球可拖拽键位，点键位调整参数或删除，选择 **保存** 生效。编辑时暂停输出。长按浮球切换暂停，拖动浮球可改变位置。
6. 按 F10 切换映射，点击通知或首页 **结束映射** 停止会话。首页 **关闭守护端** 请求特权端退出。退出测试画布或目标应用会暂停输入。切换应用按约 300 ms 轮询前台状态，部分 ROM 存在延迟或不报告事件。

### 激活路径

- **手机无线配对**　Android 11+ 手机接入可信 Wi-Fi，打开开发者选项中的无线调试。进入流键的无线调试页，在通知配对或分屏模式下打开系统的配对码窗口。核实本机配对端口，输入六位码。若自动发现失败，手动填写系统无线调试主页的连接端口再点重新连接。使用 [libadb-android](https://github.com/MuntashirAkon/libadb-android) 3.1.1 和 Conscrypt 2.5.3，密钥保存在 AndroidKeyStore。只请求启动本应用的服务。结束调试后可在系统中撤销配对。
- **Shizuku**　先按 [Shizuku 指南](https://shizuku.rikka.app/guide/setup/) 启动 Shizuku 13+。Android 11+ 可用其手机端无线调试流程。随后在流键中选择 Shizuku 授权。服务通过 UserService 在已授权身份下运行。
- **USB ADB**　电脑安装 [Android Platform Tools](https://developer.android.com/tools/releases/platform-tools) 和 Python 3.9+。保持手机解锁，允许自己的电脑调试。将 adb 加入 PATH，执行下方脚本。Windows 可运行 activate.cmd，macOS 可运行 activate.command 或直接运行 Python。
- **无线 ADB**　在 Android 11+ 的无线调试页选择使用配对码配对设备。配对端口和连接端口通常不同，分别替换下面示例。代码在 adb 提示时输入，脚本不记录配对码。详见 [ADB 无线配对](https://developer.android.com/tools/adb)。
- **Root**　仅在已有 Root 且明确授权的手机使用。首页可选择框架或 uinput 后端，启动时请求 Root 默认关闭。不要同时启动多个后端。切换前先关闭守护端，必要时重启手机。

```sh
adb devices
python3 scripts/activate.py

# Android 11+ 无线配对和连接示例
python3 scripts/activate.py --pair 192.168.1.23:37111 --connect 192.168.1.23:39831

# 多设备时指定序列号
python3 scripts/activate.py --serial DEVICE_SERIAL
```

在 Actions 的产物目录运行时去掉路径中的 `scripts/`。默认通过 app_process 启动框架桥和 Rust 原生运行时。可选 `--uinput` 使用独立 Rust 二进制，需要系统允许创建虚拟触摸屏。电脑脚本按 Android 主用户和通用 APK 的安装路径设计。重新开机、撤销调试、重新安装后可能需要重新授权。

## 默认键位和布局

| 键 | 行为 |
|---|---|
| W A S D | 左侧方向轮盘 |
| 反引号（扫描码 41） | 进入或退出鼠标视角 |
| 鼠标左键 | 视角中开火 |
| 空格 | 按住右侧触点 |
| F10 | 清理活动触点并切换映射 |

每个包默认有三套本地布局，可新增命名布局、切换、编辑 JSON、从文件或剪贴板导入、导出和恢复上次保存。包名不符会拒绝覆盖。导入 [训练布局](examples/training.json) 时在首页选择 **测试布局 → 导入并替换**，核对后保存。该样例另含 Alt 临时释放鼠标、F 连点、E 施法与 Esc 取消、左 Shift + Q 双指滑动宏，以及左摇杆。

按键使用 Linux evdev 扫描码。鼠标左、右、中键为 272、273、274，滚轮上/下为 768、769。滚轮是瞬时事件，建议绑定定时点按或宏。摇杆 axis 0 和 1 分别为左右摇杆。扳机映射至 312/313，部分设备需按实际轴布局调整。键位图标大小与触点移动半径分开调节。

配置版本仍为 1，0.1.0 布局可直接读取。tuning 是每套布局的可选快捷设置，params 是单个键位的可选附加参数。切换布局快捷键建议在每套布局中设置相同扫描码。坐标以屏幕宽高归一化到 0–1，半径以屏幕高度为单位，rotation 取 0–3 表示顺时针四分之一圈数。通常保持 0，应用自动更新当前横竖屏像素尺寸。切换方向会退出编辑状态并重新读取已保存布局。

- `hold`、`tap`、`repeat` 支持物理按住、定时点按、按住连点。ms 和 interval 的单位为毫秒。params.burst 为 0 时按住重复，正值指定次数。order 可按顺序逐点前进或一次执行整组。
- `pad` 的 keys 按上、左、下、右排列。绑定主键须等于第一个方向键。stick 支持轴、死区、反转 Y。
- `sight` 的 sx、sy 分别控制水平和垂直增益。dead 为原始移动死区，smooth 为滤波比例，accel 为加速度，idle 为空闲抬指毫秒数。视角模式尝试独占独立外接鼠标，失败时可能仍看到系统指针。不会独占触屏。
- `fire` 的 recoil 每 50 ms 取一项，-100 到 100，负值向上，正值向下。空数组关闭拖动。params.fire_ms 为 0 时按住开火，正值按 fire_gap 间隔连点。recoil_key 为 0 时自动拖动，其他值按键控制。
- `cast` 按下后移动鼠标控制方向，松开提交。cancel 键将触点移至 target 再抬起。请把 target 调至游戏的取消区。params.direction 的 0、1、2、3 分别对应鼠标、左摇杆、右摇杆和立即施放。
- `macro` 支持 down、up、wait、slide、pair_slide、release。finger 从 0 到 9。release 后续步骤等到物理键松开再执行，repeat 为 true 时按住循环并在松开时取消。宏需配对所有按下与抬起，按住循环须包含正时长步骤。最多 256 步。可用 modifiers 指定需同时按住的其他键。编辑器提供双击、滑动及双指缩放预设。key_down、key_up 和 restore 用于映射键操作，mode 设置射击模式，loop 和 end_loop 执行 1–999 次非嵌套循环。循环边界须释放指令产生的键和触点。按住循环与等待松键互斥。
- 配置限制为 256 KiB，最多 128 个绑定。引擎管理最多 10 个活动触点。宏会按最大并发数量预留槽位，容量不足拒绝新动作。暂停、失联、切换布局和设备断开会撤销对应状态。

## 构建与验证

| 目录 | 负责内容 |
|---|---|
| crates/input-types、input-capture | 统一类型、非阻塞 evdev、poll、inotify、轴范围与热插拔 |
| crates/config-schema、mapping-engine、macro-runtime | 强类型 JSON、状态机、定时任务与触点所有权 |
| crates/touch-injector | 坐标旋转、Linux Type B 事件编码、uinput |
| crates/daemon-ipc、mappingd | 带长度和序号的本地 Unix socket、UID 验证、心跳、Rust 守护进程与 JNI |
| android/app | Kotlin 界面、悬浮编辑器、测试画布、前台监测、Shizuku 及 MotionEvent 适配 |
| scripts | Android 双架构构建及桌面激活脚本 |

安装 [Rust stable](https://rustup.rs/) 后在仓库根目录运行以下命令。纯逻辑测试可在 macOS 上运行，真实 evdev 和 uinput 需要 Linux 或 Android。

```sh
rustup component add rustfmt clippy
rustup target add aarch64-linux-android armv7-linux-androideabi
cargo fmt --all --check
cargo check --locked --workspace --all-targets
cargo test --locked --workspace
cargo check --locked --workspace --target aarch64-linux-android --target armv7-linux-androideabi
cargo run --release --locked -p mapping-engine --example replay
```

回放使用虚拟时间轴，每 1 ms 一个输入报告。预热 1 万次后采样 60 万次并输出 CPU 计算时间分位数。结果不含真实 USB、系统调度、JNI、Binder、屏幕刷新和应用响应。

GitHub 工作流安装 JDK 17、Gradle 8.11.1、Android 35、Build Tools 35.0.0 和 NDK 28.2.13676358。使用 AGP 8.9.2、Kotlin 2.1.20、Shizuku API 13.1.5。直接配置 NDK Clang 链接 Rust 二进制和共享库，无须另装 cargo-ndk。使用 [Gradle Setup](https://github.com/gradle/actions/blob/main/docs/setup-gradle.md) 下载固定版本。若自行在 Linux 或 macOS 构建，先安装上述 JDK、Gradle、Android 命令行工具及 Rust 目标，在有权接受 SDK 许可的环境运行以下命令。

```sh
sdkmanager --install "platforms;android-35" "build-tools;35.0.0" "ndk;28.2.13676358"
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/28.2.13676358"
bash scripts/build.sh
```

## 验收边界

本机验证 Rust，APK 由 GitHub Actions 编译并验签。真机尚未验收。功能对照依据可见资源和操作说明，原应用的默认值、时序与内部换算并未全部确认。当前版本使用自有协议和 JSON 格式，未提供其他产品的配置转换、商业授权、广告、账号云端或原厂接口。没有通用命令终端。

- 手柄采用常见 Linux HID 轴布局，特殊厂商轴序与复合设备需实测。同一型号的手柄共享校准。鼠标采用设备原始报告频率，未提供修改硬件轮询率的选项。自定义鼠标光标需要独立鼠标节点且系统允许独占。切换视角、热插拔与混合输入应在画布复测。
- 状态栏网络项表示网络类型。处理峰值为当前连接内输入事件在守护端处理并提交的最大耗时。画布帧率仅统计本应用绘制，其他应用的 FPS 显示为未知。软键盘可见信号受系统窗口策略影响，输入文本前请手动确认已暂停。

- Android 框架注入需要实际权限并依赖系统接口，uinput 需要内核允许。无法保证所有厂商 ROM、分屏、多显示器和游戏兼容。请勿关闭系统安全策略以强行启用。
- 前台识别依赖系统使用事件，切出应用可能存在短暂延迟。输入法、锁屏、真实触屏共用及强杀恢复都需真机复测。映射前先在测试画布验证，输入敏感内容前请停止映射。应用不保存原始键盘历史或配对码。
- 在测试画布分别测试 WASD 斜移、视角边界、点击、双指宏、F10、拔插设备、旋转、锁屏、断开授权和停止进程。观察活动触点能否回到零。任何异常先停止会话，再关闭守护端。真机延迟需用相同外设和刷新率做对照测量。
