//! Two catalogs in one table: English (source) and Simplified Chinese.
//!
//! `t!` resolves the key in a `const`, so a typo fails the build without a code generator or
//! a network dependency. Add a language by adding one column to every row.
//!
//! The Chinese column follows the Cloudflare dashboard's own Simplified Chinese wording
//! (`账户 ID`, `访问密钥 ID`, `秘密访问密钥`, `存储桶`), so the settings page reads the same as
//! the page the credentials come from. English is shown only for names that are names
//! (`Cloudflare R2`, `English`), never for a label the dashboard translates.

use std::fmt::Display;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const TEXTS: &[(&str, [&str; 2])] = &[
    ("app.name", ["Music", "音乐"]),
    ("nav.music", ["Music", "音乐"]),
    ("nav.settings", ["Settings", "设置"]),
    ("common.delete", ["Delete", "删除"]),
    ("common.cancel", ["Cancel", "取消"]),
    ("common.play", ["Play", "播放"]),
    ("common.pause", ["Pause", "暂停"]),
    ("common.back", ["Back", "返回"]),
    ("common.not_chosen", ["Not chosen", "未选择"]),
    ("common.cover_of", ["Cover of {{title}}", "{{title}} 的封面"]),
    // Sheets.
    ("sheet.this_song", ["this song", "这首歌"]),
    ("sheet.delete_title", ["Delete song", "删除歌曲"]),
    (
        "sheet.delete_message",
        [
            "Deletes \u{201c}{{title}}\u{201d} from R2 and this device's cache. It cannot be undone.",
            "将从 R2 和本机缓存中删除《{{title}}》。此操作不可撤销。",
        ],
    ),
    ("sheet.cache_title", ["Clear local cache", "清空本地缓存"]),
    (
        "sheet.cache_message",
        [
            "Deletes the audio, lyrics and covers stored on this device. The song list and the R2 files stay and download again on play.",
            "会删除本机保存的音频、歌词和封面；歌曲列表与 R2 文件保留，下次播放时再下载。",
        ],
    ),
    ("sheet.cache_confirm", ["Clear cache", "清空缓存"]),
    ("sheet.creds_title", ["Remove R2 credentials", "清除 R2 凭据"]),
    (
        "sheet.creds_message",
        [
            "Only the access key saved on this device is removed. Songs on R2 and this device's cache stay.",
            "只删除这台设备保存的访问密钥。R2 上的歌曲和本机缓存不会被删除。",
        ],
    ),
    ("sheet.creds_confirm", ["Remove credentials", "清除凭据"]),
    ("sheet.sleep_title", ["Sleep timer", "定时关闭"]),
    (
        "sheet.sleep_message",
        [
            "Pauses playback when the time is up.",
            "到达设定时间后自动暂停播放。",
        ],
    ),
    (
        "sheet.sleep_remaining",
        ["Pauses playback in {{time}}.", "{{time}} 后自动暂停播放。"],
    ),
    ("sheet.sleep_minutes", ["{{minutes}} minutes", "{{minutes}} 分钟"]),
    ("sheet.sleep_off", ["Turn off the timer", "关闭定时"]),
    // Music list.
    ("music.search", ["Search", "搜索"]),
    ("music.search_clear", ["Clear search", "清除搜索"]),
    (
        "music.search_placeholder",
        ["Search songs, artists or lyrics", "搜索歌曲、艺术家或歌词"],
    ),
    ("music.add", ["Add music", "添加音乐"]),
    ("music.connect", ["Connect Cloudflare R2", "连接 Cloudflare R2"]),
    (
        "music.connect_hint",
        ["R2 is not connected. Tap to enter the credentials.", "尚未连接 R2，点此填写凭据"],
    ),
    ("music.sync_failed", ["Refresh failed: {{error}}", "刷新失败：{{error}}"]),
    ("music.sync_dismiss", ["Dismiss this notice", "关闭这条提示"]),
    ("music.empty_title", ["No songs yet", "还没有歌曲"]),
    (
        "music.empty_message",
        [
            "Tap + in the top left to pick audio, lyrics and a cover, then upload them to your own R2 bucket.",
            "点左上角的 + 选择音频、歌词和封面，上传到自己的 R2 仓库。",
        ],
    ),
    ("music.no_match_title", ["No results", "没有找到"]),
    (
        "music.no_match_message",
        [
            "Try another title, artist or lyric.",
            "换一个歌名、艺术家或歌词片段试试。",
        ],
    ),
    ("music.row_cached", ["Local", "本地"]),
    ("music.row_cloud", ["Cloud", "云端"]),
    ("music.mini_playing", ["Playing {{title}}", "正在播放 {{title}}"]),
    ("music.mini_lyrics", ["Open lyrics", "打开歌词"]),
    ("music.mini_lyrics_word", ["Lyric", "词"]),
    ("music.row_label", ["{{title}}, {{artist}}", "{{title}}，{{artist}}"]),
    (
        "music.row_label_lyric",
        ["{{title}}, lyric: {{line}}", "{{title}}，歌词：{{line}}"],
    ),
    // Reorder mode: the header button, its hint, and what the sortable list announces.
    ("music.reorder", ["Reorder", "排序"]),
    ("music.reorder_done", ["Done reordering", "完成排序"]),
    ("music.list_label", ["Song list", "歌曲列表"]),
    ("music.pin_top", ["Pin to top", "置顶"]),
    ("sort.move_up", ["Move up", "上移"]),
    ("sort.move_down", ["Move down", "下移"]),
    ("sort.drop_here", ["Drop items here", "拖到这里"]),
    (
        "sort.lift",
        [
            "Picked up {{item}}, position {{position}} of {{total}}. Use Up and Down arrows to move, Enter or Space to drop, Escape to cancel.",
            "已拿起 {{item}}，第 {{position}} 项，共 {{total}} 项。用上下方向键移动，回车或空格放下，Esc 取消。",
        ],
    ),
    (
        "sort.lift_group",
        [
            "Picked up {{item}} in {{group}}, position {{position}} of {{total}}. Use Up and Down arrows to move, Enter or Space to drop, Escape to cancel.",
            "已拿起 {{group}} 中的 {{item}}，第 {{position}} 项，共 {{total}} 项。用上下方向键移动，回车或空格放下，Esc 取消。",
        ],
    ),
    (
        "sort.preview",
        ["{{item}}, position {{position}} of {{total}}", "{{item}}，第 {{position}} 项，共 {{total}} 项"],
    ),
    (
        "sort.preview_group",
        [
            "{{item}}, {{group}}, position {{position}} of {{total}}",
            "{{item}}，{{group}}，第 {{position}} 项，共 {{total}} 项",
        ],
    ),
    (
        "sort.dropped",
        ["Dropped {{item}} at position {{position}} of {{total}}", "已放下 {{item}}，第 {{position}} 项，共 {{total}} 项"],
    ),
    (
        "sort.dropped_group",
        [
            "Dropped {{item}} in {{group}}, position {{position}} of {{total}}",
            "已放下 {{item}}，位于 {{group}} 第 {{position}} 项，共 {{total}} 项",
        ],
    ),
    (
        "sort.kept",
        ["{{item}} kept at position {{position}} of {{total}}", "{{item}} 仍在第 {{position}} 项，共 {{total}} 项"],
    ),
    (
        "sort.kept_group",
        [
            "{{item}} kept in {{group}}, position {{position}} of {{total}}",
            "{{item}} 仍在 {{group}} 第 {{position}} 项，共 {{total}} 项",
        ],
    ),
    (
        "sort.moved",
        ["Moved {{item}} to position {{position}} of {{total}}", "已将 {{item}} 移到第 {{position}} 项，共 {{total}} 项"],
    ),
    (
        "sort.moved_group",
        [
            "Moved {{item}} to {{group}}, position {{position}} of {{total}}",
            "已将 {{item}} 移到 {{group}} 第 {{position}} 项，共 {{total}} 项",
        ],
    ),
    (
        "sort.cancelled",
        [
            "Reorder cancelled. {{item}} returned to original position.",
            "已取消排序，{{item}} 回到原来的位置。",
        ],
    ),
    // Detail page.
    ("detail.now_playing", ["Now playing", "正在播放"]),
    ("detail.empty_title", ["Nothing playing", "没有正在播放的歌"]),
    ("detail.empty_message", ["Pick a song from the list.", "回到音乐列表选一首。"]),
    ("detail.delete", ["Delete this song", "删除这首歌"]),
    ("detail.collapse", ["Back to the song list", "返回歌曲列表"]),
    ("detail.back_to_song", ["Back to the song", "返回歌曲详情"]),
    ("detail.back_to_list", ["Back to the list", "返回歌曲列表"]),
    ("detail.lyrics_page", ["Lyrics", "歌词"]),
    ("detail.edit", ["Edit song", "编辑歌曲"]),
    ("detail.edit_lyrics", ["Edit lyrics", "编辑歌词"]),
    ("detail.lyrics_open", ["Open lyrics", "打开歌词"]),
    ("detail.caching", ["Downloading and decoding…", "正在下载并解码…"]),
    (
        "detail.cloud_hint",
        [
            "Not cached on this device; it downloads from R2 on play.",
            "本机没有缓存，播放时会从 R2 下载。",
        ],
    ),
    ("detail.lyrics_empty_title", ["No lyrics yet", "还没有歌词"]),
    (
        "detail.lyrics_empty_message",
        [
            "Pick an .lrc file when uploading; timed lyrics follow playback.",
            "上传歌曲时选一个 .lrc 文件；带时间轴的歌词会跟着播放高亮。",
        ],
    ),
    ("detail.lyric_jump", ["Play from {{time}}", "从 {{time}} 开始播放"]),
    (
        "detail.lyrics_return",
        [
            "Back to the current line in {{seconds}}s",
            "{{seconds}} 秒后回到当前歌词",
        ],
    ),
    ("detail.mute", ["Mute", "静音"]),
    ("detail.unmute", ["Unmute", "取消静音"]),
    ("detail.volume", ["Volume", "音量"]),
    ("detail.volume_percent", ["{{percent}}%", "{{percent}}%"]),
    ("detail.prev", ["Previous song", "上一首"]),
    ("detail.next", ["Next song", "下一首"]),
    ("detail.sleep_timer", ["Sleep timer", "定时关闭"]),
    (
        "detail.sleep_remaining",
        ["Sleep timer, {{time}} left", "定时关闭，剩余 {{time}}"],
    ),
    ("detail.repeat_all", ["Repeat all", "列表循环"]),
    ("detail.repeat_one", ["Repeat one", "单曲循环"]),
    ("detail.repeat_off", ["Repeat off", "顺序播放"]),
    // Add page.
    ("add.header", ["Add music", "添加音乐"]),
    ("add.audio", ["Audio file", "音频文件"]),
    ("add.audio_title", ["Choose audio", "选择音频"]),
    ("add.audio_filter", ["Audio", "音频"]),
    ("add.cover", ["Cover image (optional)", "封面图片（可选）"]),
    ("add.cover_title", ["Choose cover", "选择封面"]),
    ("add.image_filter", ["Images", "图片"]),
    ("add.lyrics", ["Lyrics .lrc (optional)", "歌词 .lrc（可选）"]),
    ("add.lyrics_title", ["Choose lyrics", "选择歌词"]),
    ("add.lyrics_filter", ["Lyrics", "歌词"]),
    ("add.picker_failed", ["Could not open the file picker", "无法打开文件选择器"]),
    ("add.title", ["Title", "歌曲名"]),
    ("add.title_placeholder", ["For example: Aurora", "例如：Aurora"]),
    ("add.artist", ["Artist (optional)", "艺术家（可选）"]),
    ("add.artist_placeholder", ["Unknown artist", "未知艺术家"]),
    (
        "add.needs_r2",
        [
            "Uploading needs Cloudflare R2. The audio, lyrics and cover go there and stay on this device.",
            "上传需要先连接 Cloudflare R2。音频、歌词和封面都会存进去，并在本机保留一份。",
        ],
    ),
    ("add.open_settings", ["Enter credentials in Settings", "去设置填写凭据"]),
    (
        "add.hint",
        [
            "Audio is written to this device's cache first, then uploaded to R2; it plays offline afterwards.",
            "音频会先写入本机缓存，再上传到 R2；上传完成后即可离线播放。",
        ],
    ),
    ("add.uploading", ["Uploading…", "正在上传…"]),
    ("add.upload", ["Upload to R2", "上传到 R2"]),
    ("add.busy", ["Hashing, decoding and uploading…", "正在计算哈希、解码并上传…"]),
    ("add.progress", ["Uploading {{pct}}%", "上传中 {{pct}}%"]),
    // Edit pages.
    ("edit.header", ["Edit song", "编辑歌曲"]),
    ("edit.title", ["Title", "歌曲名"]),
    ("edit.artist", ["Artist", "艺术家"]),
    ("edit.cover", ["Cover", "封面"]),
    ("edit.cover_keep", ["Keep the current cover", "保持当前封面"]),
    ("edit.cover_change", ["Choose a new cover", "选择新封面"]),
    ("edit.lyrics", ["Lyrics", "歌词"]),
    ("edit.lyrics_count", ["{{count}} lines", "{{count}} 行"]),
    ("edit.lyrics_none", ["No lyrics", "还没有歌词"]),
    (
        "edit.audio_locked",
        [
            "The audio file cannot be replaced. To play a different recording of this song, upload it as a new song.",
            "音频文件不能替换。想换成另一份音源，请把它作为新歌上传。",
        ],
    ),
    (
        "edit.needs_r2",
        [
            "Editing writes to R2 first, so connect it in Settings before saving.",
            "编辑会先写入 R2，请先在设置里连接。",
        ],
    ),
    ("edit.save", ["Save", "保存"]),
    ("edit.saving", ["Saving…", "正在保存…"]),
    ("edit.lyrics_header", ["Edit lyrics", "编辑歌词"]),
    (
        "edit.lyrics_placeholder",
        ["[00:12.00] first line", "[00:12.00] 第一句歌词"],
    ),
    ("edit.lyrics_import", ["Choose a .lrc file", "选择 .lrc 文件"]),
    (
        "edit.lyrics_hint",
        [
            "Timed LRC lines follow playback; plain text shows without a highlight. Saving writes to R2 first and then to this device.",
            "带时间轴的 LRC 会跟着播放高亮，纯文本歌词不显示高亮。保存时先写入 R2，成功后再写本机。",
        ],
    ),
    ("edit.lyrics_clear", ["Delete the lyrics", "删除歌词"]),
    ("edit.lyrics_empty_title", ["Delete lyrics", "删除歌词"]),
    (
        "edit.lyrics_empty_message",
        [
            "Removes the lyrics from R2 and from this device. The song itself stays.",
            "会从 R2 和本机删除歌词，歌曲本身保留。",
        ],
    ),
    // Settings.
    ("settings.interface", ["Interface", "界面"]),
    ("settings.language", ["Language", "语言"]),
    ("settings.language_system", ["Follow system", "跟随系统"]),
    ("settings.appearance", ["Appearance", "外观"]),
    ("settings.appearance_system", ["Follow system", "跟随系统"]),
    ("settings.appearance_light", ["Light", "浅色"]),
    ("settings.appearance_dark", ["Dark", "深色"]),
    ("settings.layout", ["Layout", "布局"]),
    ("settings.top_pad", ["Distance from the top", "距顶部高度"]),
    ("settings.row_h", ["Song row height", "歌曲行高"]),
    ("settings.nav_h", ["Bottom bar height", "底部导航高度"]),
    ("settings.nav_y", ["Bottom bar content offset", "底部栏内容垂直位置"]),
    ("settings.cloud", ["Cloudflare R2", "Cloudflare R2"]),
    ("settings.account", ["Account ID or S3 endpoint", "账户 ID 或 S3 端点"]),
    ("settings.access", ["Access key ID", "访问密钥 ID"]),
    (
        "settings.access_placeholder",
        ["Access key ID from the R2 API token", "R2 API 令牌里的访问密钥 ID"],
    ),
    ("settings.secret", ["Secret access key", "秘密访问密钥"]),
    ("settings.secret_placeholder", ["Kept in the system vault", "保存在系统保险柜"]),
    ("settings.bucket", ["Bucket name", "存储桶名称"]),
    (
        "settings.creds_hint",
        [
            "These come from an R2 API token under \u{201c}Manage API tokens\u{201d}, not from a Cloudflare global API token. Creating the bucket needs Admin read & write on that token.",
            "凭据来自 R2 的“管理 API 令牌”，不是 Cloudflare 全局 API Token。需要自动建桶时给该令牌 Admin 读写权限。",
        ],
    ),
    (
        "settings.bucket_hint",
        [
            "Saving checks the bucket: a missing one is created, and this app's library.json marker is written.",
            "保存后会检查存储桶；不存在就自动创建，并写入本应用的 library.json 标记。",
        ],
    ),
    ("settings.save", ["Save and connect", "保存并连接"]),
    ("settings.clear_creds", ["Remove R2 credentials", "清除 R2 凭据"]),
    ("settings.library", ["Song list", "歌曲列表"]),
    ("settings.cache", ["Local cache", "本地缓存"]),
    (
        "settings.cache_hint",
        [
            "A song downloads when you play it, and its audio, lyrics and cover then stay on this device. Offline, a slow network or a VPN never affects songs you have played.",
            "歌曲在播放时下载，音频、歌词和封面随后永久保留在本机。断网、慢网或再开 VPN 都不影响已经播放过的歌。",
        ],
    ),
    (
        "settings.cache_count",
        ["{{songs}} songs · {{files}} files", "{{songs}} 首 · {{files}} 个文件"],
    ),
    (
        "settings.lyrics_indexed",
        [
            "{{count}} songs can be found by their lyrics",
            "{{count}} 首歌可以按歌词搜索",
        ],
    ),
    ("settings.clear_cache", ["Clear local cache", "清空本地缓存"]),
    ("settings.about", ["About", "关于"]),
    (
        "settings.about_body",
        [
            "Rust + Rune. Songs, lyrics and covers live in your own Cloudflare R2; a complete cache always stays on this device.",
            "Rust + Rune。歌曲、歌词和封面存放在你自己的 Cloudflare R2；本机始终保留完整缓存。",
        ],
    ),
    ("settings.unset", ["Not connected", "未连接"]),
    ("settings.configured", ["Credentials saved, waiting for a refresh", "已保存凭据，等待刷新"]),
    ("settings.vault_loading", ["Reading the saved credentials…", "正在读取系统保险柜中的凭据…"]),
    ("settings.checking", ["Checking the bucket…", "正在检测存储桶…"]),
    ("settings.ready_created", ["Created and connected {{bucket}}", "已创建并连接 {{bucket}}"]),
    (
        "settings.ready_marked",
        ["Initialised and connected {{bucket}}", "已初始化并连接 {{bucket}}"],
    ),
    ("settings.ready", ["Connected {{bucket}}", "已连接 {{bucket}}"]),
    (
        "settings.syncing_body",
        ["Refreshing the song list…", "正在刷新歌曲列表…"],
    ),
    ("settings.last_sync", ["Last refresh: {{when}}", "上次刷新：{{when}}"]),
    ("settings.just_now", ["just now", "刚刚"]),
    ("settings.minutes_ago", ["{{n}} minutes ago", "{{n}} 分钟前"]),
    ("settings.hours_ago", ["{{n}} hours ago", "{{n}} 小时前"]),
    ("settings.days_ago", ["{{n}} days ago", "{{n}} 天前"]),
    // Toasts and form errors.
    (
        "toast.creds_cleared",
        ["R2 credentials removed; the local cache is untouched", "已清除 R2 凭据，本地缓存仍然保留"],
    ),
    ("toast.cache_cleared", ["Local cache cleared", "本地缓存已清空"]),
    ("toast.uploaded", ["Upload finished; added to the library", "上传完成，已加入音乐库"]),
    ("toast.deleted", ["Song deleted", "歌曲已删除"]),
    ("toast.edited", ["Song updated", "歌曲信息已更新"]),
    ("toast.lyrics_saved", ["Lyrics saved", "歌词已保存"]),
    ("toast.pinned", ["{{title}} pinned to top", "已将 {{title}} 置顶"]),
    (
        "toast.recovered",
        ["Recovered {{count}} songs from the bucket", "已从存储桶恢复 {{count}} 首歌"],
    ),
    ("settings.recover", ["Recover from bucket", "从存储桶恢复"]),
    (
        "settings.recover_hint",
        [
            "Adds entries for audio files the song list lost, then renames them from the edit page.",
            "把歌曲列表里丢失的音频重新加入；加回来之后可以在编辑页改名字。",
        ],
    ),
    ("settings.recovering", ["Recovering…", "正在恢复…"]),
    ("error.need_creds", ["Enter the R2 credentials in Settings first", "请先在设置中填写 R2 凭据"]),
    (
        "error.vault_save",
        [
            "Could not save the credentials to the system vault: {{error}}",
            "无法把凭据保存到系统保险柜：{{error}}",
        ],
    ),
    (
        "error.vault_read",
        [
            "Could not read the credentials saved in the system vault: {{error}}",
            "无法读取系统保险柜中已保存的凭据：{{error}}",
        ],
    ),
    (
        "error.vault_delete",
        [
            "Could not remove the credentials from the system vault: {{error}}",
            "无法从系统保险柜删除凭据：{{error}}",
        ],
    ),
    (
        "error.vault_damaged",
        [
            "The credentials in the system vault are damaged; enter them again",
            "系统保险柜中的凭据已损坏，请重新填写",
        ],
    ),
    ("error.pick_audio", ["Choose an audio file", "请选择音频文件"]),
    ("error.need_title", ["Enter a song title", "请填写歌曲名"]),
    (
        "error.need_r2",
        ["Connect Cloudflare R2 in Settings first", "请先在设置中连接 Cloudflare R2"],
    ),
    ("error.timeout", ["Connection timed out", "连接超时"]),
    ("error.need_account", ["Enter the account ID or S3 endpoint", "请填写账户 ID 或 S3 端点"]),
    ("error.need_access", ["Enter the access key ID", "请填写访问密钥 ID"]),
    ("error.need_secret", ["Enter the secret access key", "请填写秘密访问密钥"]),
    ("error.bucket_len", ["The bucket name must be 3 to 63 characters", "存储桶名称需为 3–63 个字符"]),
    (
        "error.bucket_dash",
        ["The bucket name cannot start or end with -", "存储桶名称不能以 - 开头或结尾"],
    ),
    (
        "error.bucket_chars",
        [
            "The bucket name may only contain lowercase letters, digits and -",
            "存储桶名称只能包含小写字母、数字和 -",
        ],
    ),
    ("error.no_config_dir", ["There is no configuration directory", "没有配置目录"]),
    ("error.create_config_dir", ["Could not create the configuration directory: {{error}}", "无法创建配置目录：{{error}}"]),
    ("error.write_settings", ["Could not write the settings: {{error}}", "无法写入设置：{{error}}"]),
    ("error.save_settings", ["Could not save the settings: {{error}}", "无法保存设置：{{error}}"]),
    ("error.bad_audio_type", ["Choose an MP3, M4A, AAC, FLAC, OGG, Opus or WAV file", "请选择 MP3、M4A、AAC、FLAC、OGG、Opus 或 WAV 音频"]),
    ("error.decode", ["Could not decode the audio: {{error}}", "无法解码音频：{{error}}"]),
    ("error.bad_cover_type", ["Choose a PNG, JPG, WEBP or GIF image for the cover", "封面请选择 PNG、JPG、WEBP 或 GIF 图片"]),
    ("error.create_dir", ["Could not create the cache directory: {{error}}", "无法创建缓存目录：{{error}}"]),
    ("error.not_cached", ["This song is not downloaded yet; connect R2 in Settings first", "这首歌还没有下载到本机，请先在设置中连接 R2"]),
    ("error.no_remote_audio", ["The audio for this song is missing from R2", "R2 中找不到这首歌的音频文件"]),
    ("error.play", ["Could not play this song: {{error}}", "无法播放这首歌：{{error}}"]),
    ("error.audio_output", ["Could not open the audio output: {{error}}", "无法打开音频输出：{{error}}"]),
    ("error.file_too_large", ["The file is too large ({{size}} MB); the limit is {{max}} MB", "文件太大（{{size}} MB），上限是 {{max}} MB"]),
    ("error.read_file", ["Could not read the file: {{error}}", "无法读取文件：{{error}}"]),
    ("error.read_path", ["Could not read {{path}}: {{error}}", "无法读取 {{path}}：{{error}}"]),
    ("error.read_failed", ["Read failed: {{error}}", "读取失败：{{error}}"]),
    ("error.over_limit", ["The file is over the {{max}} MB limit", "文件超过 {{max}} MB 上限"]),
    ("error.no_parent", ["There is no parent directory", "没有父目录"]),
    ("error.write_cache", ["Could not write the cache: {{error}}", "无法写入缓存：{{error}}"]),
    ("error.save_cache", ["Could not save the cache: {{error}}", "无法保存缓存：{{error}}"]),
    ("error.library_format", ["The song list is malformed: {{error}}", "歌曲列表格式错误：{{error}}"]),
    ("error.foreign_bucket", ["This bucket belongs to another app", "该存储桶属于另一个应用"]),
    ("error.clear_cache", ["Could not clear the cache: {{error}}", "无法清空缓存：{{error}}"]),
    (
        "error.song_missing",
        [
            "This song is no longer in the remote song list; refresh and try again",
            "这首歌已不在云端歌曲列表中，刷新后再试",
        ],
    ),
    ("song.unknown_artist", ["Unknown artist", "未知艺术家"]),
    // R2 client errors.
    ("r2.empty_account", ["The account ID or endpoint is empty", "账户 ID 或端点为空"]),
    ("r2.network", ["Network error: {{error}}. Reaching R2 usually needs a working proxy or VPN.", "网络连接失败：{{error}}。访问 R2 通常需要可用的代理/VPN。"]),
    ("r2.auth", ["Authentication failed (401). Check the access key ID and the secret access key.", "认证失败（401）。请检查访问密钥 ID 和秘密访问密钥。"]),
    ("r2.forbidden", ["Not permitted (403). Make sure the R2 API token has object read & write on this bucket.", "没有权限（403）。请确认 R2 API 令牌拥有该存储桶的对象读写权限。"]),
    ("r2.create_denied", ["Could not create the bucket. Give the R2 API token Admin read & write, or create the bucket in the Cloudflare dashboard.", "无法创建存储桶。请给 R2 API 令牌 Admin 读写权限，或在 Cloudflare 控制台手动创建该存储桶。"]),
    ("r2.not_found", ["Not found (404)", "资源不存在（404）"]),
    ("r2.conflict", ["Request conflict (409)", "请求冲突（409）"]),
    ("r2.rate", ["Too many requests (429); try again later", "请求过于频繁（429），请稍后再试"]),
    ("r2.server", ["Cloudflare service error (HTTP {{code}})", "Cloudflare 服务错误（HTTP {{code}}）"]),
    ("r2.too_large", ["The file is over the size limit", "文件超过大小上限"]),
    ("r2.bad_response", ["R2 returned a response this app cannot handle: {{error}}", "R2 返回了无法处理的响应：{{error}}"]),
];

const fn eq(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

pub const fn key_pair(key: &str) -> [&'static str; 2] {
    let mut i = 0;
    while i < TEXTS.len() {
        if eq(TEXTS[i].0, key) {
            return TEXTS[i].1;
        }
        i += 1;
    }
    panic!("unknown i18n key")
}

static LOCALE: AtomicUsize = AtomicUsize::new(0);

pub fn locale() -> usize {
    LOCALE.load(Ordering::Acquire)
}

pub fn set_locale(index: usize) -> bool {
    if index > 1 {
        return false;
    }
    LOCALE.swap(index, Ordering::AcqRel) != index
}

pub fn system_locale() -> usize {
    match sys_locale::get_locale() {
        Some(tag) if tag.to_ascii_lowercase().starts_with("zh") => 1,
        _ => 0,
    }
}

pub fn find_locale(id: &str) -> Option<usize> {
    match id {
        "zh-CN" | "zh-Hans" | "zh" => Some(1),
        "en" => Some(0),
        _ => None,
    }
}

pub fn render(template: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut text = template.to_string();
    for (name, value) in args {
        text = text.replace(&format!("{{{{{name}}}}}"), &value.to_string());
    }
    text
}

/// Translate a key. The key is resolved in a `const`, so a typo fails the build.
#[macro_export]
macro_rules! t {
    ($key:literal) => {{
        const PAIR: [&'static str; 2] = $crate::i18n::key_pair($key);
        PAIR[$crate::i18n::locale()]
    }};
}

/// Translate a key with `{{name}}` placeholders.
#[macro_export]
macro_rules! tf {
    ($key:literal, $args:expr) => {{
        let template = $crate::t!($key);
        $crate::i18n::render(template, $args)
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_is_unique_and_both_languages_are_filled() {
        for (index, (key, pair)) in TEXTS.iter().enumerate() {
            assert!(!pair[0].is_empty(), "{key} has no English text");
            assert!(!pair[1].is_empty(), "{key} has no Chinese text");
            assert!(
                TEXTS[index + 1..].iter().all(|(other, _)| other != key),
                "{key} appears twice; key_pair would resolve the first only"
            );
        }
    }

    #[test]
    fn the_cloud_fields_use_the_dashboards_chinese() {
        assert_eq!(
            key_pair("settings.account"),
            ["Account ID or S3 endpoint", "账户 ID 或 S3 端点"]
        );
        assert_eq!(
            key_pair("settings.access"),
            ["Access key ID", "访问密钥 ID"]
        );
        assert_eq!(
            key_pair("settings.secret"),
            ["Secret access key", "秘密访问密钥"]
        );
        assert_eq!(key_pair("settings.bucket"), ["Bucket name", "存储桶名称"]);
    }

    #[test]
    fn templates_keep_unknown_placeholders_verbatim() {
        assert_eq!(
            render("{{a}} and {{b}}", &[("a", &1)]),
            "1 and {{b}}",
            "a missing argument must stay visible instead of blanking the text"
        );
    }
}
