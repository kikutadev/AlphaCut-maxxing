# AlphaCut-maxxing

![AlphaCut-maxxing](assets/banner.png)

[English (README.md)](README.md)

AlphaCut-maxxing は BEN3 モデルで画像の背景をローカルに透過させるアプリです。ソースリポジトリは [github.com/yebisu0529-ship-it/AlphaCut-maxxing](https://github.com/yebisu0529-ship-it/AlphaCut-maxxing) です。Rust + ONNX Runtime の単一エンジンが、デスクトップアプリ、右クリックメニュー連携、CLI、MCP Server の 4 つの入り口を支えています。推論はすべて手元のマシンで完結します。出力はフル解像度の RGBA PNG (ソフトアルファ付き) で元画像の隣に保存され、元画像自体は変更されません。PNG / JPEG / WebP / BMP / TIFF の静止画に対応し、EXIF の向きは推論前に反映され、読み込み上限は 16384x16384 と 50 メガピクセルです。Cargo パッケージは `alphacut-maxxing` (ライブラリ名は `alphacut_maxxing`) で、CLI バイナリは `alphacut`、デスクトップ GUI バイナリは `alphacut-desktop`、macOS のアプリバンドルは `AlphaCut-maxxing.app` として出荷されます。

## ブランドアセット

`assets/` フォルダにブランド資産をまとめています。README 冒頭のヒーローバナーは `assets/banner.png`、プロダクトロゴは `assets/logo.png` です。アプリアイコンは `icon.png`、`icon-256.png`、`icon-64.png` の 3 サイズを用意し、Windows の実行ファイルには `build.rs` が `assets/app.rc` 経由で `icon.ico` を埋め込み、macOS バンドルには `icon.icns` を使います。Linux のメニュー連携は `assets/icon-256.png` を hicolor アイコンとして導入します。

## 4 つの入り口

### デスクトップアプリ (`alphacut-desktop`)

- ファイルやフォルダをウィンドウにドロップするとバッチ処理が始まります。フォルダは深さ 3 まで走査し、1 バッチは最大 64 枚です。**Choose images** ボタンや Ctrl+O (macOS は Cmd+O) でも開始できます。
- Linux を Wayland で使う場合、上流の `winit` はドラッグ & ドロップでファイルドロップイベントを発行しないため、**Choose images** / Ctrl+O でバッチを開始するか、`WINIT_UNIX_BACKEND=x11` を付けて起動して X11/XWayland 経由で動かしてください。
- プレビューの背景は `Checker` / `Dark` / `Light` / `Green` から切り替えられます。
- 比較表示は左右に並べる `Side-by-side` と、ドラッグで境界を動かせる `Split Slider` の 2 種類です。
- `2x flip ensemble` を有効にすると、左右反転させた入力で 2 回目の推論を行い、2 枚のマスクを平均します。髪の毛やグラスなどの細かいエッジが安定します。
- **Settings** とプレビューツールバーの **Strength** スライダーで、カットアウトの積極さを `-100` から `100` の範囲でリアルタイムに調整できます (既定は `0`、プラスは淡いフリンジを除去、マイナスは細かい髪や半透明の部分を保持)。モデル推論の再実行は不要で、**Save adjusted PNG** を押すとキャッシュしたマスクから新しいカットアウトを保存します。`strength` も `settings.json` に保存されます。
- 設定 (バックエンド、モデルパス、flip ensemble、strength、プレビュー背景、比較モード) は `settings.json` に保存され、次回の起動でも引き継がれます。Windows は `%APPDATA%\AlphaCut-maxxing`、macOS は `~/Library/Application Support/AlphaCut-maxxing`、Linux は `$XDG_CONFIG_HOME/alphacut-maxxing` (既定は `~/.config/alphacut-maxxing`) に置かれます。
- 出力は元画像の隣に `<名前>_cutout.png` として書き込まれ、同名があると ` (2)`, ` (3)` の連番が付きます。書き込みは一時ファイル経由のアトミック処理で、途中まで書かれた PNG が既存ファイルを置き換えることはありません。結果ビューには元の解像度と、各画像を処理したデバイスが表示されます。

### 右クリックメニュー / Quick Action

- **Windows エクスプローラー** では、コンテキストメニュー項目 `AlphaCut-maxxing · 背景を透過` を、対応する各拡張子について `HKCU\Software\Classes\SystemFileAssociations` 配下に現在のユーザー権限で登録します。管理者権限は不要で、他のソフトに影響を与えずに解除できます。導入はデスクトップアプリの **Settings** か `alphacut menu install` で行います。Windows 11 では **その他のオプションを確認** の下に現れます。
- **macOS Finder** では、導入すると Quick Action バンドル `AlphaCut-maxxing.workflow` が `~/Library/Services` に書き込まれ、画像ファイルの右クリックに **クイックアクション → AlphaCut-maxxing** が追加されます。導入方法は Windows と同じ `menu install` と **Settings** です。Quick Action はアプリを `--cut` 付きで呼び出します。Finder の **このアプリケーションで開く** への登録は意図的に行っておらず、画像ファイルの関連付けは変更されません。
- **Linux** では、`alphacut menu install` (またはデスクトップアプリの **Settings**) を実行すると、`.desktop` ランチャー、hicolor PNG アイコン (`assets/icon-256.png`)、GNOME Files (Nautilus) スクリプト、KDE Dolphin サービスメニューが導入され、デスクトップとファイルマネージャーの右クリックから背景透過を実行できます。
- `menu uninstall` で解除、`menu status` で導入状態を確認できます。
- [Flect](integrations/flect/README.md) を使うと、Flect 自身のバッチ用エクスプローラー連携のバックエンドとして BEN3 を組み込めます。

### CLI (`alphacut`)

Windows (PowerShell) では次のように実行します。

```powershell
.\alphacut.exe cut photo.jpg illustration.png
.\alphacut.exe cut --backend cpu --threads 8 photo.jpg -o photo-alpha.png
.\alphacut.exe cut --backend gpu --adapter 0 --json photo.jpg
.\alphacut.exe cut --flip-ensemble photo.jpg
.\alphacut.exe cut --strength 30 photo.jpg
.\alphacut.exe doctor --json
.\alphacut.exe menu install
```

macOS / Linux では次のように実行します。

```bash
./alphacut cut photo.jpg
./alphacut doctor --json
./alphacut menu install
```

- `cut` は 1 枚以上の画像を受け付けます。`--backend` は `auto` (GPU を試し、失敗したら CPU へフォールバック) / `cpu` / `gpu`。`--adapter` は Windows の DirectML デバイス番号、`--threads` はスレッド数、`--flip-ensemble` で反転 2 パスを有効化、`--strength -100..=100` でカットアウトの積極さを調整 (既定は `0`、プラスは淡いフリンジを除去、マイナスは細かい髪や半透明の部分を保持)、`--json` で入力ごとの JSON 結果、`--profile <prefix>` で ONNX Runtime のプロファイリングトレース、`-o` で単一入力の出力先 PNG を指定します。
- `doctor` は解決済みのモデルパス、ランタイムライブラリ、要求したバックエンド、アクティブなデバイス、GPU フォールバックの有無などを表示します。`--json` で同じ内容を JSON として出力します。
- `menu install` は現在のユーザー向けに右クリック連携を登録します (既定では CLI の隣にあるデスクトップ実行ファイルを使い、`--desktop <path>` で変更できます)。Windows ではレジストリ項目、macOS では Quick Action バンドル、Linux では `.desktop` ランチャーとファイルマネージャー連携が対象です。`menu uninstall` で解除、`menu status` で状態を表示します。

### MCP Server (`alphacut mcp`)

`alphacut mcp` は同じエンジンを Model Context Protocol (stdio) 経由で AI クライアントに提供します。

- `remove_background` は `inputs` (絶対パスの画像 1 から 64 枚)、省略可能な `output` (1 入力のときだけ指定できる新規 `.png` の絶対パス)、省略可能な `flip_ensemble`、省略可能な `strength` (整数、`-100` から `100`、既定は `0`) を受け付け、画像ごとの成否、出力パス、解像度、デバイスを返します。元画像は保持されます。
- `get_engine_status` は解決済みのモデル、ランタイムライブラリ、アクティブなバックエンドとデバイスを返し、実行前に環境を確認できます。最初の `remove_background` 呼び出しがセッションを初期化するまで、`active_device` は `null` で `engine_loaded` は `false` です。
- MCP プロセスを起動したままにしておくと、読み込み済みのモデルを次回の呼び出しでも再利用します。Server は起動したユーザーと同じファイルシステム権限で動作します。

## 対応プラットフォーム

| プラットフォーム | 状態 | CPU | GPU | ネイティブランタイム |
| --- | --- | --- | --- | --- |
| Windows x64 | 実機で検証済み | 対応 | DirectML | `tools/install-runtime.ps1` が配置する `onnxruntime.dll` + `DirectML.dll` (Windows ML 2.6.93、内包する ONNX Runtime 1.30.1) |
| macOS Apple Silicon (arm64) | 実装と CI ビルドは整備済み、実機での検証は未実施 | 対応 | CoreML | `tools/install-runtime-macos.sh` が配置する `libonnxruntime.dylib` (ONNX Runtime 1.31.1) |
| macOS Intel (x86_64) | システムのランタイムで動作 | 対応 | 非対応 | Homebrew の `onnxruntime` を `ALPHACUT_ORT` で指定 |
| Linux x64 / arm64 | ファーストクラス対応 (ビルド済み tarball、デスクトップアプリ / CLI / MCP、メニュー連携) | 対応 | NVIDIA CUDA EP (`ALPHACUT_ORT` で CUDA 対応 `libonnxruntime.so` を指定、API 30 以上) | 同梱の MIT ライセンス ONNX Runtime 1.31.1 CPU (`libonnxruntime.so` + `libonnxruntime_providers_shared.so`)、`tools/install-runtime-linux.sh` で再配置 |

- `auto` はまず GPU を試し、初期化できない場合は CPU にフォールバックします。フォールバックはすべての入り口で表示されます。
- CoreML は `MLProgram` 形式、`FastPrediction` 特殊化、静的入力形状、全コンピュートユニットで動作します。コンパイル済みプログラムは `~/Library/Caches/AlphaCut-maxxing/coreml-cache` にキャッシュされ、`ALPHACUT_COREML_CACHE` で変更できます。
- macOS 用のピン留め済み NuGet パッケージには `osx-arm64` のライブラリのみが含まれます。Intel Mac では `brew install onnxruntime` の後で `ALPHACUT_ORT` を設定してください (例 `/usr/local/lib/libonnxruntime.dylib`)。macOS では `/opt/homebrew/lib` と `/usr/local/lib` も自動的に検索されます。
- Linux はファーストクラス対応です。リリース tarball `alphacut-maxxing-linux-x64.tar.gz` (`.sha256` 付き) には MIT ライセンスの ONNX Runtime 1.31.1 CPU ランタイム (`libonnxruntime.so` + `libonnxruntime_providers_shared.so`) が同梱され、`tools/install-runtime-linux.sh` が再配置し、`tools/package-linux.sh` がパッケージ化します。`ALPHACUT_ORT` を API 30 以上を公開する CUDA 対応 `libonnxruntime.so` に向けると NVIDIA CUDA Execution Provider が有効になり、システムパスの `/usr/local/lib` と `/usr/lib` もフォールバックとして使われます。`alphacut menu install` (またはデスクトップアプリの **Settings**) がデスクトップランチャーとファイルマネージャーの右クリック項目を導入します。
- ランタイムライブラリは ONNX Runtime API 30 以上を公開している必要があります。
- `tools/package-macos.sh` が組み立てる `AlphaCut-maxxing.app` は macOS 14 以降が対象です (ピン留めした ONNX Runtime 1.31.1 の arm64 dylib が `minos 14.0.0` を要求するため)。モデルは `Contents/Resources/model` に、ランタイムは `Contents/Frameworks` に格納されます。

## クイックスタート

### ビルド済みリリースパッケージ

GitHub Releases から各プラットフォームのパッケージをダウンロードして展開します。Windows は `alphacut-maxxing-win-x64.zip`、macOS は `alphacut-maxxing-macos-arm64.zip`、Linux は `alphacut-maxxing-linux-x64.tar.gz` で、それぞれ `.sha256` チェックサムファイルが付きます。アーカイブには実行ファイル、ランタイムとモデルの準備スクリプト、同梱のサードパーティ通知が入っています。

**Windows (`alphacut-maxxing-win-x64.zip`)**

```powershell
powershell -ExecutionPolicy Bypass -File .\install-runtime.ps1
powershell -ExecutionPolicy Bypass -File .\tools\prepare-model.ps1
.\alphacut-desktop.exe
```

`install-runtime.ps1` が実行ファイルの隣にランタイム DLL を配置します。`tools\prepare-model.ps1` は最初の 1 回だけ `uv` を必要とし、展開したフォルダに `model\ben3-1024.onnx` を書き出します。スクリプトは `powershell -ExecutionPolicy Bypass -File` 経由で実行します。ダウンロードした ZIP の中身には Zone.Identifier マークが付き、既定の実行ポリシーでは直接実行できないためです。あとは `.\alphacut-desktop.exe` を起動するか、`.\alphacut.exe doctor` で構成を確認できます。

**macOS (`alphacut-maxxing-macos-arm64.zip`)**

```bash
./tools/prepare-model.sh
xattr -dr com.apple.quarantine "AlphaCut-maxxing.app"
open "AlphaCut-maxxing.app"
```

リリース ZIP には MIT ライセンスの `libonnxruntime.dylib` (Apple Silicon 用) が `AlphaCut-maxxing.app/Contents/Frameworks` に同梱されているため、ダウンロードした方は `./tools/prepare-model.sh` だけでよく、`~/Library/Application Support/AlphaCut-maxxing/model/ben3-1024.onnx` にモデルが書き出されます。同梱バンドルはアドホック署名のため、開く前に `xattr -dr com.apple.quarantine "AlphaCut-maxxing.app"` で macOS の隔離フラグを外してください。`install-runtime-macos.sh` が `~/Library/Application Support/AlphaCut-maxxing` に `libonnxruntime.dylib` を配置しますが、実行するのはランタイムを再導入するときか、`.app` を使わずスタンドアロンの CLI を使うときだけです。`AlphaCut-maxxing.app` は署名済みバンドルを書き換えずにそのまま開いてください。

**Linux (`alphacut-maxxing-linux-x64.tar.gz`)**

```bash
sha256sum -c alphacut-maxxing-linux-x64.tar.gz.sha256
tar -xzf alphacut-maxxing-linux-x64.tar.gz
./tools/prepare-model.sh
./alphacut-desktop
```

展開したフォルダには MIT ライセンスの ONNX Runtime 1.31.1 CPU (`libonnxruntime.so` + `libonnxruntime_providers_shared.so`) が同梱されているため、ダウンロードした方は `./tools/prepare-model.sh` だけでよく、`${XDG_DATA_HOME:-~/.local/share}/alphacut-maxxing/model/ben3-1024.onnx` にモデルが書き出されます。`./tools/install-runtime-linux.sh` はフォルダを移動したときやランタイムを入れ直すときに、同梱のランタイムを再配置します。`./alphacut-desktop` で GUI を開き、`./alphacut cut` と `./alphacut doctor` で CLI を使えます。`./alphacut menu install` が `.desktop` ランチャーと GNOME Files (Nautilus)、KDE Dolphin の右クリック項目を追加します。

### Windows

```powershell
cargo build --locked --release --target x86_64-pc-windows-msvc
.\tools\prepare-model.ps1
.\tools\install-runtime.ps1 -Destination .\target\x86_64-pc-windows-msvc\release
.\tools\package-windows.ps1 -WithRuntime -Model .\dist\model\ben3-1024.onnx -Zip
.\dist\alphacut-maxxing-win-x64\alphacut-desktop.exe
```

ビルドには Rust 1.92 以上と MSVC Build Tools、モデル変換には最初の 1 回だけ `uv` が必要です。展開済みのリリースフォルダでは、DLL が足りないときに `.\install-runtime.ps1` を実行すると実行ファイルの隣にランタイムが配置されます。

### macOS

```bash
cargo build --locked --release
./tools/install-runtime-macos.sh --dest target/release
./tools/prepare-model.sh
./tools/package-macos.sh --model dist/model/ben3-1024.onnx --with-runtime --zip
open dist/alphacut-maxxing-macos/"AlphaCut-maxxing.app"
```

ビルドには Rust 1.92 以上と Xcode Command Line Tools、モデル変換には最初の 1 回だけ `uv` が必要です。`./tools/install-runtime-macos.sh` を `--dest` なしで実行すると `~/Library/Application Support/AlphaCut-maxxing` に `libonnxruntime.dylib` が配置され、署名済み `.app` を書き換えずに CLI やバンドルから読み込めます。`.app` を使わず CLI だけ動かす場合は `target/release/alphacut` を実行します。

### Linux

```bash
cargo build --locked --release
export ALPHACUT_MODEL=/path/to/ben3-1024.onnx
export ALPHACUT_ORT=/path/to/libonnxruntime.so
./target/release/alphacut cut photo.jpg
```

`libonnxruntime.so` を `/usr/local/lib` に置けば `ALPHACUT_ORT` は不要です。GUI をビルドするには X11 / Wayland / Mesa の開発パッケージが必要で、実行にはディスプレイサーバーが必要です。配布用パッケージは `tools/package-linux.sh` が組み立て、`tools/install-runtime-linux.sh` が MIT ライセンスの ONNX Runtime 1.31.1 CPU (`libonnxruntime.so` + `libonnxruntime_providers_shared.so`) を配置します。`ALPHACUT_ORT` を CUDA 対応の `libonnxruntime.so` (API 30 以上) に向けると、NVIDIA CUDA Execution Provider による GPU 推論も使えます。

## モデルの用意と変換

`tools/prepare-model.ps1` (Windows) と `tools/prepare-model.sh` (macOS / Linux) が、エンジンが読み込む ONNX グラフを作ります。ピン留めした [BEN3 safetensors チェックポイント](https://huggingface.co/StudioYebisu-ship-it/BEN3-safetensors-ComfyUI/tree/daa332318560b94800483f8670cbaf0c5dd1c4e9) と [ComfyUI-BEN3](https://github.com/yebisu0529-ship-it/ComfyUI-BEN3/tree/cfce04a13e61694af02745df5314a39ccf09498f) の `ben3_runtime.py` をダウンロードして SHA-256 を検証し、`uv` 管理の Python 3.13 環境にピン留め済みの依存パッケージを入れて `tools/export_ben3.py` を実行し、既定では `dist/model/ben3-1024.onnx` を書き出します。`--size 512|768|1024` で固定入力サイズを選べ、`--weights` / `--reference` / `--output` でローカルのファイルを再利用できます。

既定では selected-head 最適化が適用されます。これは [ben3-mlx](https://github.com/kikutadev/ben3-mlx/tree/6788e4467a33e3d2dd15512c48c124e13c886830) から取った手法で、分類器が選んだマスクヘッドを ArgMax で特定し、そのヘッドの畳み込み重みだけを Gather するようグラフを書き換えます。最後の空間畳み込みとポイントワイズ畳み込みでは、使われない 2 つのヘッドは実行されません。元の 3 ヘッド構成のグラフを比較用に書き出すには `--all-mask-heads` (`-AllMaskHeads`) を付けます。

推論パイプラインの残りは Rust 側が担います。Lanczos4 で固定サイズへリサイズし、ImageNet の平均と標準偏差で正規化し、固定サイズで推論し、予測アルファをバイリニアで元解像度へ拡大してから、既存のアルファチャンネルにマスクを掛けてソフトアルファとして合成します。完全に透明なピクセル (`alpha == 0`) は RGB チャンネルが 0 に設定され、除去した背景の内容がファイルに残らず、出力もコンパクトになります。入力の ICC カラープロファイルは出力 PNG に保持されます。出力はアトミックに書き込まれるため、途中まで書かれた PNG が既存ファイルを置き換えることはありません。`--flip-ensemble` (GUI では 2x flip ensemble) を付けると、反転入力による 2 回目の推論とマスク平均が追加されます。

モデルとランタイムの探索順序は次のとおりです。

- `--model` / `--ort` フラグとデスクトップの **Settings** が最優先で、次いで環境変数 `ALPHACUT_MODEL`、`ALPHACUT_ORT`、`ALPHACUT_COREML_CACHE`。レガシー名の `BEN3_MODEL`、`BEN3_ORT`、`BEN3_COREML_CACHE` も引き続きフォールバックとして認識されます。
- ユーザーのデータとキャッシュの場所は、Windows が `%LOCALAPPDATA%\AlphaCut-maxxing` (レガシー名は `BEN3 Cutout`)、macOS が `~/Library/Application Support/AlphaCut-maxxing` と `~/Library/Caches/AlphaCut-maxxing/coreml-cache` (レガシー名は `BEN3 Cutout` と `ben3-cutout`)、Linux が `${XDG_DATA_HOME:-~/.local/share}/alphacut-maxxing` と `${XDG_CACHE_HOME:-~/.cache}/alphacut-maxxing/runtime-cache` (レガシー名は `ben3-cutout`)。従来名のフォルダが存在すれば、そちらもフォールバックとして使われます。
- モデルのフォールバック先は、実行ファイルの隣の `model/ben3-1024.onnx`、macOS `.app` 内の `Contents/Resources/model`、ユーザーのデータフォルダ内の `model/ben3-1024.onnx` (Windows は `%LOCALAPPDATA%\AlphaCut-maxxing\model\ben3-1024.onnx`、macOS は `~/Library/Application Support/AlphaCut-maxxing/model/ben3-1024.onnx`、Linux は `${XDG_DATA_HOME:-~/.local/share}/alphacut-maxxing/model/ben3-1024.onnx`)。
- ランタイムのフォールバック先は、この探索順で、実行ファイルの隣、macOS では `.app` 内の `Contents/Frameworks`・`/opt/homebrew/lib`・`/usr/local/lib`・`~/Library/Application Support/AlphaCut-maxxing`、Linux では `${XDG_DATA_HOME:-~/.local/share}/alphacut-maxxing`・`/usr/local/lib`・`/usr/lib`・`/usr/lib/x86_64-linux-gnu`・`/usr/lib/aarch64-linux-gnu`・`/usr/lib64`。

## MCP クライアント設定

MCP クライアントの設定には CLI の絶対パスと引数 `mcp` を指定します。

```json
{
  "mcpServers": {
    "alphacut-maxxing": {
      "command": "C:\\Apps\\AlphaCut-maxxing\\alphacut.exe",
      "args": ["mcp"]
    }
  }
}
```

macOS の `.app` ではバンドル内の実行ファイルを指定します。

```json
{
  "mcpServers": {
    "alphacut-maxxing": {
      "command": "/Applications/AlphaCut-maxxing.app/Contents/MacOS/alphacut",
      "args": ["mcp"]
    }
  }
}
```

これで `remove_background` と `get_engine_status` の両方がクライアントから使えます。たとえば `C:\Photos\portrait.jpg` や `/Users/you/Photos/portrait.jpg` の背景透過を依頼すると、入力の隣に PNG を書き出すか、`output` で別の場所の新規 `.png` パスを指定できます。

## 数値一致検証

`tools/check_parity.py` が、Rust エンジンと ComfyUI-BEN3 の FP32 ベースライン (ピン留めした参照実装を PyTorch FP32 / CPU で実行) を、エクスポートした `selected-head` グラフ越しに比較します。3 枚の参照画像での結果は次のとおりです。

| 画像 | サイズ (px) | アルファ MAE (8bit) | 最大誤差 (8bit) | ComfyUI との IoU | GPU と CPU の IoU |
| --- | --- | --- | --- | --- | --- |
| `dog.jpg` | 1546x1213 | 0.0161 | 10 | 0.999809 | 1.000000 |
| `messi.jpg` | 548x342 | 0.0243 | 37 | 0.999244 | 1.000000 |
| `illustration.png` | 540x811 | 0.0130 | 12 | 0.999920 | 1.000000 |

IoU はアルファ 0.5 を境としたマスクの一致率です。GPU 行は Windows の DirectML で測定し、DirectML と CPU の出力差は全サンプルでアルファ 8bit 換算 1 段階以内でした。

## Flect 連携

[Flect 連携](integrations/flect/README.md) は、`9caf61b33995360e9e7b790532f7ddd7ca408bbb` にピン留めした [Flect](https://github.com/Ko7ayuki/Flect/tree/9caf61b33995360e9e7b790532f7ddd7ca408bbb) のビルドへパッチを当て、AI 背景透過アクションから AlphaCut-maxxing を呼び出せるようにします。エクスプローラーのコマンド、進捗表示、キャンセル、出力名は Flect 側が持ち、パッチ済みビルドは `alphacut flect --manifest <file>` を呼び出します。マニフェストは input / output ペアの JSON 配列で、CLI は 1 つの推論セッションでバッチを処理し、ファイルごとに 1 行の JSON を返します。`FLECT_BEN3_EXE` 環境変数で `alphacut.exe` の場所を伝えます。

## 上流プロジェクトとライセンス

- [PramaLLC/BEN3](https://github.com/PramaLLC/BEN3/tree/852e1a702beec9ab1d2fed2f09c9e36899f14c4e) が公開されているマルチ仮説ジェネレーターを提供しています。商用の融合ネットワークはプロプライエタリです。
- [ComfyUI-BEN3](https://github.com/yebisu0529-ship-it/ComfyUI-BEN3/tree/cfce04a13e61694af02745df5314a39ccf09498f) が参照実装と数値の基準を提供しています。
- [Studio Yebisu BEN3 safetensors](https://huggingface.co/StudioYebisu-ship-it/BEN3-safetensors-ComfyUI/tree/daa332318560b94800483f8670cbaf0c5dd1c4e9) が検証済みチェックポイントを提供しています。
- [ben3-mlx](https://github.com/kikutadev/ben3-mlx/tree/6788e4467a33e3d2dd15512c48c124e13c886830) が selected-head グラフ最適化の着想元です。
- [Flect](https://github.com/Ko7ayuki/Flect/tree/9caf61b33995360e9e7b790532f7ddd7ca408bbb) がエクスプローラー連携の接点とバッチ契約を提供しています。

アプリ本体のソースは [MIT](LICENSE) です。DINOv3 にはこのリポジトリの MIT とは別個のライセンス ([licenses/DINOv3.md](licenses/DINOv3.md)) が適用されるため、配布するモデルファイルとその ONNX 派生物には [BEN3 の表記](licenses/BEN3-MIT.txt) と DINOv3 のライセンスファイルを、Flect パッチには [Flect の Apache 2.0 ライセンス](licenses/Flect-Apache-2.0.txt) を添えてください。Windows ML ランタイムは Microsoft が別途提供・ライセンスしており、`tools/package-windows.ps1 -WithRuntime` で作成した Windows バンドルは Microsoft の別個の再頒布条件に基づいてこれを再配布するため、ランタイムを同梱する配布物には `Windows-ML-LICENSE.txt` と `Windows-ML-ThirdPartyNotices.txt` を添えてください。macOS と Linux のランタイム導入スクリプト (`tools/install-runtime-macos.sh`、`tools/install-runtime-linux.sh`) は `ONNXRuntime-LICENSE.txt` と `ONNXRuntime-ThirdPartyNotices.txt` を配置し、これらもランタイムを同梱する配布物に添えます。リリースパッケージ (`alphacut-maxxing-win-x64.zip`、`alphacut-maxxing-macos-arm64.zip`、`alphacut-maxxing-linux-x64.tar.gz`) には、埋め込みフォント、直接依存する Rust クレート、モデル / 連携 / ランタイムの各通知をまとめた [licenses/THIRD-PARTY-NOTICES.md](licenses/THIRD-PARTY-NOTICES.md) も同梱されます。
