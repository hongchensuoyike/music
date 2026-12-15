#!/usr/bin/env bash
# 构建音乐的 iOS 版，签名后装到已配对的 iPhone（同一 bundle id 原地覆盖，本地音乐保留）。
#
#   ./scripts/install-ios.command                  release 构建 + 安装 + 启动到第一台物理 iPhone
#   ./scripts/install-ios.command --debug          debug 构建（编译快，体积大）
#   ./scripts/install-ios.command --device <UDID>  指定设备（也可用 DEVICE 环境变量）
#   ./scripts/install-ios.command --simulator      装到已启动（或第一台可用）的 iOS 模拟器
#   ./scripts/install-ios.command --build-only     只产出 dist/ios/Music.app，不安装
#   ./scripts/install-ios.command --no-launch      安装但不启动
#
# 免费个人团队的描述文件只有 7 天。脚本先检查 target/ios-sign/ 里缓存的 profile；
# 没有、过期或 bundle id 不匹配时，用 ios/Provision.xcodeproj 让 Xcode 走一次自动签名
# （-allowProvisioningUpdates）申请/续期，再把新建 app 里的 embedded.mobileprovision 与
# entitlements 拿出来给真正的 music 二进制签名。所以每周跑一次本脚本就是续期 + 覆盖安装。
#
# 签名身份默认取钥匙串里第一张 Apple Development 证书；可用 IOS_SIGN_IDENTITY 覆盖，
# 团队默认 359Z5X8WKY，可用 IOS_TEAM 覆盖。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

APP_NAME="Music"
BUNDLE_ID="com.xduncle.music"
EXE="music"
TEAM="${IOS_TEAM:-359Z5X8WKY}"
IOS_MIN="${IPHONEOS_DEPLOYMENT_TARGET:-15.0}"
SIGN_ID="${IOS_SIGN_IDENTITY:-}"
DEVICE="${DEVICE:-}"

SIMULATOR=0
BUILD_ONLY=0
LAUNCH=1
PROFILE=release
CARGO_PROFILE=()
PROFILE_ARGS=(--release)

DIST="$ROOT/dist/ios"
SIGN_DIR="$ROOT/target/ios-sign"
CACHED_PROFILE="$SIGN_DIR/profile.mobileprovision"
ENTITLEMENTS="$SIGN_DIR/entitlements.plist"

say() { printf '\n\033[1;36m==> %s\033[0m\n' "$*"; }
note() { printf '%s\n' "$*" >&2; }
die() { printf '\n\033[1;31m错误：%s\033[0m\n' "$*" >&2; exit 1; }

usage() { sed -n '2,19p' "$0" | sed 's/^# \{0,1\}//'; }

while [ $# -gt 0 ]; do
    case "$1" in
        -D|--device)
            shift
            [ $# -gt 0 ] || die "--device 需要一个 UDID。"
            DEVICE="$1"
            ;;
        --device=*) DEVICE="${1#*=}" ;;
        -d|--debug)
            PROFILE=debug
            CARGO_PROFILE=()
            PROFILE_ARGS=()
            ;;
        -r|--release)
            PROFILE=release
            PROFILE_ARGS=(--release)
            ;;
        --simulator|--sim) SIMULATOR=1 ;;
        --build-only) BUILD_ONLY=1 ;;
        --no-launch) LAUNCH=0 ;;
        -h|--help) usage; exit 0 ;;
        *) die "未知参数：$1（用 --help 查看用法）" ;;
    esac
    shift
done

[ "$(uname -s)" = Darwin ] || die "install-ios.command 只能在 macOS 上运行。"
command -v xcrun >/dev/null 2>&1 || die "没找到 xcrun，请先安装 Xcode。"
command -v xcodebuild >/dev/null 2>&1 || die "没找到 xcodebuild，请先安装 Xcode。"
command -v cargo >/dev/null 2>&1 || die "没找到 cargo。先装 Rust：https://rustup.rs"
[ -f "$ROOT/Cargo.toml" ] || die "脚本的上一级目录不是 music 项目根目录。"

VERSION="$(awk -F'"' '/^version[[:space:]]*=/{print $2; exit}' "$ROOT/Cargo.toml")"
[ -n "$VERSION" ] || die "无法从 Cargo.toml 读取版本号。"
BUILD="$(date +%Y%m%d%H%M)"

if [ "$SIMULATOR" -eq 1 ]; then
    RUST_TARGET=aarch64-apple-ios-sim
    PLATFORM=iphonesimulator
    SDK=iphonesimulator
else
    RUST_TARGET=aarch64-apple-ios
    PLATFORM=iphoneos
    SDK=iphoneos
fi

rustup target list --installed 2>/dev/null | grep -qx "$RUST_TARGET" \
    || die "缺少 Rust 目标。执行：rustup target add $RUST_TARGET"
xcrun --sdk "$SDK" --show-sdk-version >/dev/null 2>&1 \
    || die "Xcode 里没有 iOS SDK（${SDK}）。"

[ -f "$ROOT/assets/app-icon-1024.png" ] \
    || die "缺少 assets/app-icon-1024.png。先在 scripts 里跑 npm install && node icons.mjs。"

# ---- 选设备 ----------------------------------------------------------------

physical_devices() {
    xcrun devicectl list devices --columns identifier --columns Fidelity --hide-default-columns 2>/dev/null \
        | awk '$NF == "physical" { print $1 }'
}

if [ "$SIMULATOR" -eq 0 ] && [ "$BUILD_ONLY" -eq 0 ]; then
    if [ -z "$DEVICE" ]; then
        DEVICE="$(physical_devices | head -n1)"
    fi
    [ -n "$DEVICE" ] || die "没有找到已配对的 iPhone。先在 Xcode 里配对并信任设备，或断开后重连。"
    physical_devices | grep -qx "$DEVICE" \
        || die "devicectl 不认识设备 ${DEVICE}（已配对：$(physical_devices | tr '\n' ' ')）"
    say "目标 iPhone：$DEVICE"
else
    [ -n "$DEVICE" ] || DEVICE=""
fi

# ---- 描述文件：缓存的有效就复用，过期就让 Xcode 续期 -----------------------

profile_app_id() {
    security cms -D -i "$1" 2>/dev/null | plutil -extract Entitlements.application-identifier raw -o - - 2>/dev/null || true
}

profile_expiry() {
    security cms -D -i "$1" 2>/dev/null | plutil -extract ExpirationDate raw -o - - 2>/dev/null || true
}

profile_ok() {
    local path="$1" appid expiry exp_s now_s
    [ -f "$path" ] || return 1
    appid="$(profile_app_id "$path")"
    [ "$appid" = "$TEAM.$BUNDLE_ID" ] || return 1
    expiry="$(profile_expiry "$path")"
    exp_s="$(date -j -f "%Y-%m-%dT%H:%M:%SZ" "$expiry" +%s 2>/dev/null)" || return 1
    now_s="$(date +%s)"
    # 提前一天续期，别在临近过期时安装
    [ "$exp_s" -gt $((now_s + 86400)) ] || return 1
    if [ -n "$DEVICE" ]; then
        security cms -D -i "$path" 2>/dev/null | plutil -extract ProvisionedDevices xml1 -o - - 2>/dev/null \
            | grep -q "$DEVICE" || return 1
    fi
    return 0
}

mint_profile() {
    local log="$SIGN_DIR/xcodebuild.log"
    mkdir -p "$SIGN_DIR"
    say "没有可用的描述文件，让 Xcode 为 $BUNDLE_ID 申请（免费团队 7 天有效）"
    note "  如果弹出登录或钥匙串授权，请允许一次；之后每周由本脚本自动续期。"
    xcodebuild -project "$ROOT/ios/Provision.xcodeproj" -target Provision \
        -configuration Release -sdk iphoneos -destination 'generic/platform=iOS' \
        -allowProvisioningUpdates \
        SYMROOT="$SIGN_DIR/Build" OBJROOT="$SIGN_DIR/Obj" \
        DEVELOPMENT_TEAM="$TEAM" PRODUCT_BUNDLE_IDENTIFIER="$BUNDLE_ID" \
        IPHONEOS_DEPLOYMENT_TARGET="$IOS_MIN" \
        build >"$log" 2>&1 \
        || { tail -n 25 "$log" >&2; die "Xcode 自动签名失败（完整日志：${log}）。"; }

    local stub="$SIGN_DIR/Build/Release-iphoneos/Provision.app"
    [ -f "$stub/embedded.mobileprovision" ] \
        || die "Xcode 没有在构建产物里留下 embedded.mobileprovision（日志：${log}）。"

    cp "$stub/embedded.mobileprovision" "$CACHED_PROFILE"
    security cms -D -i "$CACHED_PROFILE" \
        | plutil -extract Entitlements xml1 -o "$ENTITLEMENTS" - \
        || die "无法从描述文件里取出 Entitlements。"
    rm -rf "$stub" "$SIGN_DIR/Build" "$SIGN_DIR/Obj"

    [ "$(profile_app_id "$CACHED_PROFILE")" = "$TEAM.$BUNDLE_ID" ] \
        || die "Xcode 给的是别的 bundle id 的描述文件，删掉 $CACHED_PROFILE 后重试。"
}

ensure_profile() {
    [ -d "$SIGN_DIR" ] || mkdir -p "$SIGN_DIR"
    if profile_ok "$CACHED_PROFILE"; then
        say "描述文件有效期至 $(profile_expiry "$CACHED_PROFILE")（${BUNDLE_ID}）"
    else
        mint_profile
        say "新描述文件有效期至 $(profile_expiry "$CACHED_PROFILE")"
    fi
    if [ ! -f "$ENTITLEMENTS" ]; then
        security cms -D -i "$CACHED_PROFILE" \
            | plutil -extract Entitlements xml1 -o "$ENTITLEMENTS" - \
            || die "无法从描述文件里取出 Entitlements。"
    fi
}

# ---- 构建、打包、签名 ------------------------------------------------------

make_icon() {
    local catalog="$SIGN_DIR/Assets.xcassets"
    rm -rf "$catalog"
    mkdir -p "$catalog/AppIcon.appiconset"
    cp "$ROOT/ios/AppIcon.appiconset/Contents.json" "$catalog/AppIcon.appiconset/"
    local src="$ROOT/assets/app-icon-1024.png" spec size scale px
    for spec in 20:2 20:3 29:2 29:3 40:2 40:3 60:2 60:3 1024:1; do
        size="${spec%:*}"; scale="${spec#*:}"; px=$((size * scale))
        sips -z "$px" "$px" "$src" --out "$catalog/AppIcon.appiconset/icon-${size}@${scale}x.png" >/dev/null
    done
    mv "$catalog/AppIcon.appiconset/icon-1024@1x.png" "$catalog/AppIcon.appiconset/icon-1024.png"
    xcrun actool "$catalog" --compile "$APP" --platform "$PLATFORM" \
        --minimum-deployment-target "$IOS_MIN" --target-device iphone --app-icon AppIcon \
        --output-partial-info-plist "$SIGN_DIR/icon-partial.plist" >"$SIGN_DIR/actool.log" 2>&1 \
        || { tail -n 20 "$SIGN_DIR/actool.log" >&2; die "actool 编译图标失败。"; }
}

bundle_app() {
    local bin="$ROOT/target/$RUST_TARGET/$PROFILE/music"
    [ -f "$bin" ] || die "没有找到 ${bin}，cargo build 没有成功？"

    mkdir -p "$ROOT/dist"
    : > "$ROOT/dist/.metadata_never_index"
    APP="$DIST/$APP_NAME.app"
    rm -rf "$APP"
    mkdir -p "$APP"

    cp "$bin" "$APP/$EXE"
    chmod +x "$APP/$EXE"
    printf 'APPL????' > "$APP/PkgInfo"
    sed -e "s/__VERSION__/$VERSION/g" -e "s/__BUILD__/$BUILD/g" \
        "$ROOT/ios/Info.plist" > "$APP/Info.plist"
    cp "$ROOT/ios/PrivacyInfo.xcprivacy" "$APP/PrivacyInfo.xcprivacy"
    plutil -lint "$APP/Info.plist" >/dev/null || die "生成的 Info.plist 不合法。"

    say "编译图标"
    make_icon
}

sign_app() {
    if [ "$SIMULATOR" -eq 1 ]; then
        say "签名（模拟器 ad-hoc）"
        codesign --force --sign - "$APP"
        codesign --verify --strict "$APP"
        return
    fi

    cp "$CACHED_PROFILE" "$APP/embedded.mobileprovision"
    if [ -z "$SIGN_ID" ]; then
        SIGN_ID="$(security find-identity -v -p codesigning 2>/dev/null \
            | sed -n 's/.*"\(Apple Development: [^"]*\)"/\1/p' | head -n1)"
    fi
    [ -n "$SIGN_ID" ] || die "钥匙串里没有 Apple Development 证书。先在 Xcode 里登录 Apple ID。"
    say "签名（${SIGN_ID}）"
    codesign --force --sign "$SIGN_ID" --entitlements "$ENTITLEMENTS" \
        --generate-entitlement-der --timestamp=none --strip-disallowed-xattrs "$APP"
    codesign --verify --strict "$APP"
}

cleanup_bundle() {
    if [ -d "$APP" ]; then
        /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister \
            -u "$APP" >/dev/null 2>&1 || true
        rm -rf "$APP"
    fi
}

if [ "$SIMULATOR" -eq 0 ] && [ "$BUILD_ONLY" -eq 0 ]; then
    ensure_profile
fi

say "编译 music（${RUST_TARGET}, ${PROFILE}, iOS ${IOS_MIN}）"
IPHONEOS_DEPLOYMENT_TARGET="$IOS_MIN" cargo build --target "$RUST_TARGET" --bin music "${PROFILE_ARGS[@]+"${PROFILE_ARGS[@]}"}"

bundle_app
sign_app
say "产物：$APP"

# ---- 安装 ----------------------------------------------------------------

if [ "$BUILD_ONLY" -eq 1 ]; then
    note "  --build-only：没有安装。设备可用的 .app 需要签名后才能手动安装。"
    exit 0
fi

if [ "$SIMULATOR" -eq 1 ]; then
    UDID="$(xcrun simctl list devices booted | awk -F'[()]' '/\(Booted\)/ {print $2; exit}')"
    if [ -z "$UDID" ]; then
        UDID="$(xcrun simctl list devices available | awk -F'[()]' '/iPhone/ && /\(Shutdown\)/ {print $2; exit}')"
        [ -n "$UDID" ] || die "没有可用的 iOS 模拟器，先在 Xcode 里装一个 iPhone 模拟器。"
        say "启动模拟器 $UDID"
        xcrun simctl boot "$UDID" 2>/dev/null || true
        SIM_APP="$(xcode-select -p)/Applications/Simulator.app"
        if [ ! -d "$SIM_APP" ]; then
            SIM_APP="$(xcode-select -p)/Platforms/iPhoneSimulator.platform/Developer/Applications/Simulator.app"
        fi
        if [ -d "$SIM_APP" ]; then
            open "$SIM_APP" --args -CurrentDeviceUDID "$UDID" >/dev/null 2>&1 || true
        else
            note "  没找到 Simulator.app：在后台启动，simctl 截图照常可用。"
        fi
        xcrun simctl bootstatus "$UDID" -b >/dev/null
    fi
    say "安装到模拟器 $UDID"
    xcrun simctl terminate "$UDID" "$BUNDLE_ID" 2>/dev/null || true
    xcrun simctl install "$UDID" "$APP"
    if [ "$LAUNCH" -eq 1 ]; then
        say "启动"
        xcrun simctl launch --terminate-running-process "$UDID" "$BUNDLE_ID" >/dev/null
    fi
    note "  截屏：xcrun simctl io $UDID screenshot /tmp/music.png"
else
    say "安装到 $DEVICE"
    xcrun devicectl device install app --device "$DEVICE" "$APP" \
        || die "devicectl 安装失败（设备锁屏或未信任？解锁 iPhone 后重试）。"
    if [ "$LAUNCH" -eq 1 ]; then
        LAUNCH_LOG="$SIGN_DIR/launch.log"
        if xcrun devicectl device process launch --terminate-existing --device "$DEVICE" "$BUNDLE_ID" >"$LAUNCH_LOG" 2>&1; then
            LAUNCH_STATUS="应用已启动。"
        elif grep -q 'not been explicitly trusted\|invalid code signature\|RequestDenied' "$LAUNCH_LOG"; then
            LAUNCH_STATUS="应用已安装，但这台 iPhone 还没信任开发者证书。"
            note "  在 iPhone 上打开：设置 → 通用 → VPN 与设备管理 → 开发者 App"
            note "  选 \"$SIGN_ID\" → 信任；然后重跑本脚本（或手动打开「音乐」）。"
        else
            LAUNCH_STATUS="应用已安装；设备锁屏或未就绪，解锁后手动打开。"
            tail -n 3 "$LAUNCH_LOG" >&2
        fi
    else
        LAUNCH_STATUS="按 --no-launch 没有启动。"
    fi
    note "  $LAUNCH_STATUS"
fi

# 设备上已经装好，删掉本地产物，避免 Spotlight/LaunchServices 把 dist 里的 .app 当成第二份应用。
cleanup_bundle

say "完成"
note "  设备：$([ "$SIMULATOR" -eq 1 ] && echo "模拟器 $UDID" || echo "$DEVICE")"
note "  应用：$BUNDLE_ID $VERSION ($PROFILE)"
if [ "$SIMULATOR" -eq 0 ] && [ "$BUILD_ONLY" -eq 0 ]; then
    note "  描述文件有效期至 $(profile_expiry "$CACHED_PROFILE")"
else
    note "  描述文件：模拟器/仅构建不需要"
fi