# Music

个人自用的音乐播放器：歌曲自己上传到 **Cloudflare R2**，每首歌在播放前整首缓存到本地，之后断网、关掉代理也照样能听。曲库只认 R2 上的那份清单，所以要在设置里填 R2 的 API 凭据；多台设备共用同一个存储桶，刷新即同步。界面支持简体中文和 English。

## 演示

43 秒走一遍：音乐列表与拖动排序、搜索（歌词也能命中）、唱片页与歌词页、编辑歌词、音量调节。

https://github.com/user-attachments/assets/b3191a4f-9a55-4a3f-aa65-e05dfeb1315c

## 版权与使用范围

本项目**只供个人自用**：歌曲、封面、歌词都是用户自己上传到自己名下的**私有** R2 存储桶，App 只负责同步与播放，不托管任何内容，也不对外提供任何东西。基于著作权法，本项目**永远不会**加入对外提供歌曲的功能——公开存储桶、分享链接、公共曲库、多人共听一律不做。它的法律形态就是一个私人网盘配一个私人播放器，这个边界不随时间、功能和用户量变化。

## 截图

<table>
<tr><td align="center"><img src="docs/screenshots/list.png" width="200"><br><sub>音乐列表</sub></td><td align="center"><img src="docs/screenshots/player.png" width="200"><br><sub>播放</sub></td><td align="center"><img src="docs/screenshots/lyrics-page.png" width="200"><br><sub>歌词</sub></td></tr>
<tr><td align="center"><img src="docs/screenshots/upload.png" width="200"><br><sub>添加</sub></td><td align="center"><img src="docs/screenshots/settings-r2.png" width="200"><br><sub>设置</sub></td><td align="center"><img src="docs/screenshots/search.png" width="200"><br><sub>搜索</sub></td></tr>
<tr><td align="center"><img src="docs/screenshots/edit-song.png" width="200"><br><sub>编辑歌曲</sub></td><td align="center"><img src="docs/screenshots/edit-lyrics.png" width="200"><br><sub>编辑歌词</sub></td><td align="center"><img src="docs/screenshots/sleep-timer.png" width="200"><br><sub>定时关闭</sub></td></tr>
</table>

## 许可证

MIT 协议，全文见 [`LICENSE`](LICENSE)。

软件按「原样」提供，不附带任何明示或默示的担保；使用或无法使用本软件造成的任何后果（包括数据丢失、曲库损坏、设备故障）由使用者自行承担。项目中附带的第三方字体遵循各自许可，见 [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)。
