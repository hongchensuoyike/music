# Music

个人自用的音乐播放器：歌曲自己上传到 **Cloudflare R2**，每首歌在播放前整首缓存到本地，之后断网、关掉代理也照样能听。曲库只认 R2 上的那份清单，所以要在设置里填 R2 的 API 凭据；多台设备共用同一个存储桶，刷新即同步。界面支持简体中文和 English。

## 截图

<table>
<tr><td align="center"><img src="docs/screenshots/list.png" width="200"><br><sub>音乐列表</sub></td><td align="center"><img src="docs/screenshots/player.png" width="200"><br><sub>播放</sub></td><td align="center"><img src="docs/screenshots/lyrics-page.png" width="200"><br><sub>歌词</sub></td></tr>
<tr><td align="center"><img src="docs/screenshots/upload.png" width="200"><br><sub>添加</sub></td><td align="center"><img src="docs/screenshots/settings-r2.png" width="200"><br><sub>设置</sub></td><td></td></tr>
</table>

需要 Rust 工具链和同级目录的 Rune checkout（`../rune`）：`cargo run` 开窗口，`cargo test` 跑测试。
