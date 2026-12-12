# Music

一个用 **Rust + Rune** 写的个人音乐播放器：手机尺寸的窗口，桌面端也按手机布局显示。
歌曲、歌词和封面都放在你自己的 **Cloudflare R2** 里。启动时只拉取歌曲清单；点开一首歌
播放时才下载音频、封面和歌词，下载成功后永久保留在本机，所以断网、慢网或者关掉 VPN
之后，已经播放过的歌仍然能播放。

界面参照 TOTP Vault 的页面结构：底部只有「音乐」和「设置」两个导航按钮；音乐页直接
是歌曲列表，点歌进入歌曲详情页播放。

## 页面

| 页面 | 内容 |
| --- | --- |
| 音乐 | 左上角添加按钮、右上角搜索按钮、歌曲列表、可选的迷你播放条；点搜索按钮或在顶栏上从右往左滑，搜索框就从搜索按钮那一行滑出来，这一行只剩搜索框和搜索按钮（添加按钮先隐藏），滑出后可直接输入；搜索同时匹配歌名、艺术家、专辑和**歌词**，命中歌词时那一行直接显示命中的那一句 |
| 歌曲详情 | 顶部左右分别是收起按钮、定时关闭和删除；中间是留声机唱片，封面嵌在唱片中央，播放时唱针落在唱片上；下面依次是歌名、艺术家和三行歌词预览，点歌词进入歌词页；整页向下滑动也能收起回列表，向右滑动同样返回；底部进度条可随意拖动，松手前后都从拖动到的时间继续播放；上一首、播放/暂停、下一首、静音、循环模式（列表循环 / 单曲循环 / 顺序播放） |
| 歌词 | 顶部下箭头返回歌曲详情，整页向右滑动同样返回；完整歌词滚动并跟随播放高亮，可直接拖动或滑动查看，点一行歌词从该行的时间开始播放；手动滚动后 3 秒内不自动归位；底部是同一套播放控件 |
| 添加音乐 | 选择音频、封面、`.lrc` 歌词，填写歌名/艺术家，上传到 R2 |
| 编辑歌曲 | 歌曲详情右上角的铅笔：改歌名、艺术家、封面，也能进入歌词编辑 |
| 编辑歌词 | 直接改 `.lrc` 文本，或选一个 `.lrc` 文件替换；也可以删除歌词 |
| 设置 | 无标题栏，直接是内容：界面（语言、外观、距顶部高度、歌曲行高、底部导航高度、底部栏内容垂直位置）、R2 凭据（账户 ID 或 S3 端点、访问密钥 ID、秘密访问密钥、存储桶名称）、连接状态、上次刷新时间、本地缓存统计与清理 |

## 数据在哪里

R2 存储桶（默认 `rune-music`，可在设置里改）：

```
library.json                          # 歌曲列表（唯一的清单文件）
songs/<id>/audio.mp3                  # 音频
songs/<id>/cover.jpg                  # 封面（可选）
songs/<id>/lyrics.lrc                 # 歌词（可选）
```

写操作一律**先写云端**：上传、编辑歌曲信息、编辑歌词、删除都直接改 R2，成功之后才更新本机
缓存；失败时本机保持原样，下一次刷新把云端真相拉回来。

- 第一次保存凭据后，应用会 `HEAD` 检查存储桶；不存在就尝试 `PUT` 创建。创建成功后再写入
  `library.json`，其中 `"app": "rune-music"` 是这个桶的项目标记。已存在则直接读取使用。
- `id` 是音频内容的 SHA-256 前 20 个十六进制字符，所以同一首歌重复上传不会产生两份。
- 如果 R2 API 令牌没有建桶权限，应用会明确提示：在 Cloudflare 控制台手动创建该桶，
  或给令牌 Admin 读写权限。手动建桶后应用会自动写入标记并继续。

本机（`%APPDATA%\Rune Music`、`~/.local/share/Rune Music`，Android 是应用私有目录）：

```
settings.json         # 凭据 + 音量 + 循环模式 + 界面偏好（语言、外观、距顶部高度、行高、导航高度）
library.json          # 本地歌曲列表
library.etag          # 这份列表在 R2 上的版本（ETag），下一次刷新据此判断要不要下载
cache/<id>/audio.*    # 完整音频缓存
cache/<id>/cover.*    # 完整封面缓存
cache/<id>/lyrics.lrc # 完整歌词缓存
```

## 刷新与缓存怎么工作

- 启动和第一次保存凭据时，先 `HEAD library.json` 取它的 **ETag**（版本令牌）。与本机
  `library.etag` 相同就直接结束，一个字节都不下载；不同才 `GET` 覆盖本地列表并记下新令牌。
- 每一次写（上传、编辑、删除）成功后都顺手记下新的 ETag，所以日常刷新通常就是一个 HEAD。
- 两台设备之间不需要时间戳比较，也不合并：云端永远赢，本机是纯缓存。
- 刷新成功后会在后台把缺的歌词逐首拉下来（只拉 `.lrc`，一首几 KB），这样搜索能覆盖整个
  曲库而不只是播放过的歌。音频和封面仍然等到播放时才下载。
- 列表行显示本机缓存里的封面，分几帧解码，打开时不会卡一下；封面还没下载（没播过）或者还在
  解码时，先用同色系渐变 + 首字母的默认封面。编辑歌曲换了封面后，列表和歌曲详情页立刻换成
  新封面，不用重启。

## 搜索怎么工作

歌词的全文搜索靠一个**内存索引**：启动和缓存变化时，把所有已缓存的 `.lrc` 折成小写放进
内存（一首歌几十行，几百首也就几 MB），查询就是子串匹配。中文没有空格，子串匹配正是中文
该有的行为；将来真换成 SQLite FTS5，也要用 `trigram` 分词器才有同样的结果。

- 歌名/艺术家/专辑直接按字符串匹配，歌词才走索引。
- 索引只从本机缓存读，从不写盘：丢了、旧了都只是重建一次。
- 命中的是歌词时，列表行把艺术家换成那一句歌词，并带一个歌词图标。

## 列表顺序

默认按上传时间倒序（新的在最上面）。把一行拖到另一行上就改成手动顺序：整个列表会被重新
编号（1024、2048……）写进 `library.json` 每首歌的 `position`，再整份写回 R2，所以另一台设备
刷新后看到同样的顺序。搜索框里有内容时列表是筛选结果，不参与拖动。新上传的歌会排在手动列表
的最上面。
- 设置页的「本地缓存」里会显示「N 首歌可以按歌词搜索」，没预取完的时候一眼能看出来。
- 歌曲按需下载：打开歌曲准备播放时，缺什么下什么；成功后永久缓存，之后不再下载。
- 上传直接写到 R2：音频、封面、歌词先 PUT，最后写 `library.json`；远端清单成功后才把
  同一份字节放进本机缓存，所以刚上传的歌可以立即离线播放。
- 没有后台整库同步，也没有定时轮询；清空缓存后，下次播放会重新下载。

文件写入使用「临时文件 + rename」，崩溃不会留下半个 JSON。Unix 上 `settings.json`
以 0600 写入；凭据目前是本地明文保存（见下面的限制）。

## 为什么没有用数据库

这个应用的数据量是「一个人自己的歌」，不需要 SQL：

- 歌曲数量通常几十到几千，一个 `library.json` 足够；列表加载和搜索都在内存里完成。
- 音频、封面、歌词本来就应该是文件，放进数据库反而多一层读写和迁移成本。
- 云端的唯一真相是 R2 上的 `library.json`；本地用同名 JSON 缓存，不需要 schema 迁移。
- 真到了需要几万首、复杂查询或多用户并发的规模，再换 SQLite/服务端数据库也不迟。

所以：**设置、歌曲列表用 JSON 持久化；媒体用文件；播放器状态只在内存里。**

## 首次配置

1. 在 Cloudflare 控制台进入 **R2 → Manage R2 API Tokens**，创建一个令牌：
   - 只读写对象：`Object Read & Write`。
   - 想让应用自动创建存储桶：`Admin Read & Write`。
2. 记下**访问密钥 ID**、**秘密访问密钥**（控制台切到简体中文时就是这两个名字），以及账户首页的**账户 ID**。
3. 在应用的「设置 → 界面」里可选语言（跟随系统 / English / 简体中文）和外观（跟随系统 / 浅色 / 深色），并调整距顶部高度、歌曲行高、底部导航高度和底部栏内容垂直位置；
   顶部距离是绝对的：不再叠加系统安全区，内容从滑块指定的位置开始。
   默认值随设备形态变化：手机 20 pt，平板和 PC 0 pt；底部导航默认 65 pt，歌曲行高默认 72 pt。
   这些偏好会立刻生效并保存到本机。
4. 在「设置 → Cloudflare R2」里填入：
   - `账户 ID 或 S3 端点`：`abc123...` 或 `https://abc123.r2.cloudflarestorage.com`
   - `访问密钥 ID`
   - `秘密访问密钥`
   - `存储桶名称`：默认 `rune-music`
5. 点「保存并连接」。连接成功后，上面的状态栏会显示存储桶名，下面的填入框自动收起；
   要换凭证，点状态栏右侧的删除按钮清掉本机保存的凭据，填入框会重新出现（再点一次确认）。
   回到音乐页点左上角 `+` 上传第一首歌。

> R2 的 S3 端点在中国大陆通常需要代理/VPN。应用不会把网络请求放到 UI 线程，
> 请求失败时继续使用本地缓存，不会卡住界面。TUN 模式的代理不需要额外设置；
> 只提供 HTTP 代理的客户端，可以设置 `HTTPS_PROXY`、`HTTP_PROXY` 或 `ALL_PROXY`
> 环境变量后再启动应用。

## 运行与构建

需要与 TOTP 相同的环境：Rust 工具链，以及同级目录的 Rune checkout `../rune`。

Windows 上直接双击 `scripts\run.cmd` 就能打开窗口；它调用 `scripts\run.ps1`，缺失时会先增量编译，
其余参数原样转给程序：

```powershell
.\scripts\run.ps1 -Release                              # 发布构建后打开（首次较慢）
.\scripts\run.ps1 --snap out.png --scene music --settle
```

命令行等价写法：

```sh
cargo run                       # 打开窗口
cargo test                      # 单元测试 + Runtime 交互测试
cargo run -- --snap out.png --scene music --settle --scale 2
cargo run -- --snap out.png --scene detail --settle --scale 2 --theme light
```

`--scene` 可用的名字见 `src/scenes.rs`：`music`、`music-empty`、`music-search`、
`detail`、`lyrics`、`lyrics-hold`、`detail-sleep`、`add`、`settings`、`settings-connected`、
`settings-syncing`、`settings-error`。

发布构建：

```sh
cargo build --release
```

### 在 Windows 桌面上用起来

```powershell
scripts\install.cmd           # 构建 release，并在桌面和开始菜单放一个带图标的快捷方式
scripts\install.cmd -Remove   # 删掉这两个快捷方式
scripts\run.cmd               # 开发用：增量构建后直接开窗（不是装好的那个）
```

图标源文件是 `assets/app-icon.svg`（清新绿的波形条）：`app-icon-512.png` 由
`rune::set_app_icon` 在启动时交给窗口、任务栏和 Alt+Tab，`app-icon.ico` 是快捷方式和
资源管理器用的多尺寸版本（16/24/32/48/64/128/256）。release 构建带
`windows_subsystem = "windows"`，双击快捷方式不会附带一个黑色控制台窗口。

### 在安卓模拟器里打开

```powershell
scripts\android-emulator.cmd                  # 启动（或复用）模拟器，编译、安装并打开
scripts\android-emulator.cmd -Release         # release 构建，APK 小很多，编译更久
scripts\android-emulator.cmd -NoBuild         # 不重编译，装上次的 APK 再打开
scripts\android-emulator.cmd -NoStart         # 不启动模拟器，要求 adb 里已有设备
scripts\android-emulator.cmd --build-only     # 只产出 APK，不装
scripts\android-emulator.cmd --abi arm64-v8a  # 真机 arm64（不会启动模拟器）
```

- 默认 AVD 叫 `music-avd`：不存在时按 SDK 里最新的 x86_64 系统镜像创建，之后直接复用正在
  跑的模拟器，手动关掉才会重新启动。
- 需要 Android SDK（`ANDROID_HOME` 或 `%LOCALAPPDATA%\Android\Sdk`，含 platform-tools、
  emulator、system image、NDK、platform 和 build-tools）、JDK 21、Kotlin 编译器，以及
  `rustup target add x86_64-linux-android`。
- 打包不用 Gradle：`cargo` 编译 `cdylib`，`kotlinc` 编译 Rune 的 Kotlin 宿主和
  `android/src` 里的 `MusicActivity`，`aapt2`/`d8`/`apksigner` 负责资源、dex 和签名。
  应用 id 是 `dev.runemusic.app`；启动图标在 `android/res`，和 `assets/app-icon.svg` 是同一套
  五条波形，改图标时两边一起改。
- APK 在 `target/android/rune-music/<abi>/`；日志用 `adb logcat -s Rune`（脚本末尾也会打印
  这条命令）。
- 模拟器里的歌曲和设置存在应用私有目录，和桌面互不影响；卸载应用就会清空。

## 已知限制

- 播放使用 Rune 的 `AudioClip`：整首歌解码为 PCM。Rune 的上限约为 11 分钟
  （64M samples / 256 MiB），超长单曲会解码失败。普通 3–6 分钟歌曲没有问题。
- 云端清单是一个 `library.json`，两台设备**几乎同时**写时仍是「后写覆盖」。编辑和删除都会
  先读一次最新清单再改，窗口只有一次请求往返，一个人两台设备基本撞不上；真的丢了歌，可以在
  「设置 → 歌曲列表 → 从存储桶恢复」把桶里还在的音频补回列表（名字先用 id，再在编辑页改）。
- 歌曲列表在启动和保存凭据时刷新一次；应用运行期间另一台设备的新增/修改，需要重启应用
  或重新点「保存并连接」才会出现。
- R2 凭据目前保存在本机的 `settings.json`。如果设备多人共用，建议之后接入系统钥匙串
  （Rune 的 `credentials` 在桌面可用，Android 需要单独实现）。
- 手机布局在桌面上以 390×844 的窗口呈现；Android 已经有宿主工程（`android/` 里的清单、
  图标和 `MusicActivity`）和 `scripts\android-emulator.cmd` 一键安装，iOS 还没接（需要像
  TOTP 那样补 `ios_host`）。共享的 `src/` 代码本身不依赖桌面。

## 代码结构

```
src/lib.rs          AppSpec、poll、键盘、启动时拉取清单
src/view.rs         根视图：手机列、标题栏、页面、浮层
src/model/          Screen/State、歌曲与清单、LRC 解析、歌词索引、设置
src/cloud/          R2 SigV4 客户端、上传/同步/删除/加载任务
src/cache.rs        应用目录、原子写、缓存扫描与统计
src/theme.rs        深/浅色调色板与间距
src/ui/             音乐、歌曲详情、歌词、添加、编辑、设置和共用控件；icons.rs 是手绘的界面图标
src/scenes.rs       无窗口快照/测试夹具
src/tests/          Runtime 交互测试
```