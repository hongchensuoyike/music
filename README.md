# Music

用 **Rust + Rune** 写的个人音乐播放器：手机尺寸的窗口，桌面和 Android 用同一套界面。曲库
放在你自己的 **Cloudflare R2** 里：启动只取一份清单，点开一首歌才下载音频、封面和歌词，
之后永久留在本机，所以断网、慢网或者关掉 VPN 之后，播放过的歌照样能放。

## 大概是怎么工作的

- **云是唯一真相**：R2 上的 `library.json` 是曲库清单，音频/封面/歌词是同目录的对象文件
  （`songs/<id>/audio.mp3`、`cover.jpg`、`lyrics.lrc`），`id` 是音频的 SHA-256，同一首歌
  重复上传不会产生两份。
- **清单的 ETag 就是版本**：刷新就是 `HEAD library.json` 一次，令牌没变就一个字节都不下载；
  每次写都记下新的 ETag，所以两台设备之间不需要时间戳比较，也不需要合并，云端永远赢。
- **先云后本地**：上传、编辑歌曲、编辑歌词、删除都先写 R2，成功之后才更新本机缓存；失败时
  本机保持原样，下一次刷新把云端真相拉回来。
- **点播即缓存**：音频、封面、歌词在播放前下载，成功后永久缓存；列表里的封面分几帧解码，
  打开界面不会卡一下，封面没到之前先用渐变 + 首字母的默认封面。
- **搜索是内存索引**：把已缓存的 `.lrc` 折叠成小写放内存里做子串匹配（中文没有空格，子串
  正是中文该有的行为），歌名/艺术家/专辑直接匹配，命中歌词时那一行直接显示命中的那一句。
- **两个页签**：底部只有「音乐」和「设置」；点歌进留声机详情页，点三行歌词进歌词页，编辑
  放在详情页的铅笔里，添加和搜索在音乐页顶栏。
- **界面线程只画界面**：网络和音频解码都在别的任务里，`view` 是纯函数；数据量是「一个人
  自己的歌」，所以持久化只用 JSON + 文件，不上数据库。

## 截图

<table>
<tr><td colspan="4" align="left"><sub><b>音乐列表</b></sub></td></tr>
<tr><td align="center"><img src="docs/screenshots/music.png" width="190"><br><sub>音乐列表</sub></td><td align="center"><img src="docs/screenshots/music-playing.png" width="190"><br><sub>迷你播放条</sub></td><td align="center"><img src="docs/screenshots/music-search.png" width="190"><br><sub>搜索框</sub></td><td align="center"><img src="docs/screenshots/music-search-lyrics.png" width="190"><br><sub>命中歌词的搜索</sub></td></tr>
<tr><td align="center"><img src="docs/screenshots/music-search-light.png" width="190"><br><sub>搜索（浅色）</sub></td><td align="center"><img src="docs/screenshots/music-reorder.png" width="190"><br><sub>拖动排序</sub></td><td align="center"><img src="docs/screenshots/music-empty.png" width="190"><br><sub>空列表</sub></td><td align="center"><img src="docs/screenshots/music-light.png" width="190"><br><sub>浅色外观</sub></td></tr>
<tr><td align="center"><img src="docs/screenshots/music-current.png" width="190"><br><sub>当前歌曲</sub></td><td align="center"><img src="docs/screenshots/music-playing-current.png" width="190"><br><sub>播放中</sub></td><td></td><td></td></tr>
<tr><td colspan="4" align="left"><sub><b>歌曲详情</b></sub></td></tr>
<tr><td align="center"><img src="docs/screenshots/detail.png" width="190"><br><sub>留声机</sub></td><td align="center"><img src="docs/screenshots/detail-playing.png" width="190"><br><sub>播放中</sub></td><td align="center"><img src="docs/screenshots/detail-light.png" width="190"><br><sub>浅色</sub></td><td align="center"><img src="docs/screenshots/detail-volume.png" width="190"><br><sub>音量卡片</sub></td></tr>
<tr><td align="center"><img src="docs/screenshots/detail-volume-light.png" width="190"><br><sub>音量卡片（浅色）</sub></td><td align="center"><img src="docs/screenshots/detail-sleep.png" width="190"><br><sub>定时关闭</sub></td><td align="center"><img src="docs/screenshots/detail-hold.png" width="190"><br><sub>歌词预览暂停</sub></td><td align="center"><img src="docs/screenshots/detail-short.png" width="190"><br><sub>小窗口</sub></td></tr>
<tr><td colspan="4" align="left"><sub><b>歌词</b></sub></td></tr>
<tr><td align="center"><img src="docs/screenshots/lyrics.png" width="190"><br><sub>歌词页</sub></td><td align="center"><img src="docs/screenshots/lyrics-hold.png" width="190"><br><sub>手动滚动后的 3 秒暂停</sub></td><td align="center"><img src="docs/screenshots/lyrics-fold.png" width="190"><br><sub>折行歌词</sub></td><td align="center"><img src="docs/screenshots/lyrics-light.png" width="190"><br><sub>浅色</sub></td></tr>
<tr><td align="center"><img src="docs/screenshots/lyrics-short.png" width="190"><br><sub>短屏</sub></td><td></td><td></td><td></td></tr>
<tr><td colspan="4" align="left"><sub><b>添加与编辑</b></sub></td></tr>
<tr><td align="center"><img src="docs/screenshots/add.png" width="190"><br><sub>添加音乐</sub></td><td align="center"><img src="docs/screenshots/edit.png" width="190"><br><sub>编辑歌曲</sub></td><td align="center"><img src="docs/screenshots/edit-lyrics.png" width="190"><br><sub>编辑歌词</sub></td><td></td></tr>
<tr><td colspan="4" align="left"><sub><b>设置</b></sub></td></tr>
<tr><td align="center"><img src="docs/screenshots/settings.png" width="190"><br><sub>未连接</sub></td><td align="center"><img src="docs/screenshots/settings-connected.png" width="190"><br><sub>已连接</sub></td><td align="center"><img src="docs/screenshots/settings-syncing.png" width="190"><br><sub>同步中</sub></td><td align="center"><img src="docs/screenshots/settings-error.png" width="190"><br><sub>连接失败</sub></td></tr>
</table>

需要 Rust 工具链和同级目录的 Rune checkout（`../rune`）：`cargo run` 开窗口，`cargo test`
跑测试，`--snap <文件> --scene <名字>` 出一张截图。
