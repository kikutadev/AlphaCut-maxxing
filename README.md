# AlphaCut-maxxing

![AlphaCut-maxxing](assets/banner.png)

[日本語版 (README.ja.md)](README.ja.md)

AlphaCut-maxxing removes image backgrounds locally with the BEN3 model. One Rust + ONNX Runtime engine backs all four entrypoints (desktop app, right-click menu integrations, CLI and MCP server). All inference runs on your machine. Cutouts are saved as full-resolution RGBA PNGs with soft alpha beside the originals, which are never modified. PNG, JPEG, WebP, BMP and TIFF still images are supported, EXIF orientation is applied before inference, and loading is capped at 16384x16384 and 50 megapixels. The source lives in the [yebisu0529-ship-it/AlphaCut-maxxing](https://github.com/yebisu0529-ship-it/AlphaCut-maxxing) repository, and the product logo is [assets/logo.png](assets/logo.png).

## Entrypoints

### Desktop GUI (`alphacut-desktop`)

- Drag files or folders onto the window to start a batch. Folders are scanned up to depth 3 and a batch takes at most 64 images. **Choose images** and Ctrl+O (Cmd+O on macOS) also start a batch.
- On Linux under Wayland, upstream `winit` drag-and-drop does not emit file drop events, so start a batch with **Choose images** / Ctrl+O or launch the app with `WINIT_UNIX_BACKEND=x11` to run through X11/XWayland.
- The preview pane switches between `Checker`, `Dark`, `Light` and `Green` backdrops behind the transparent result.
- Comparison runs as `Side-by-side` columns or an interactive `Split Slider` you drag across the image.
- The optional `2x flip ensemble` runs a mirrored second pass and averages the two masks, which steadies tricky edges such as hair and glass.
- The interactive **Strength** slider in **Settings** and the preview toolbar adjusts cutout aggressiveness from `-100` to `100` (default `0`; positive removes faint fringes, negative preserves fine hair or semi-transparent detail) in real time without re-running model inference, and **Save adjusted PNG** writes a new cutout from the cached mask. `strength` also persists in `settings.json`.
- Preferences (backend, model path, flip ensemble, strength, backdrop, comparison mode) persist in `settings.json` under `%APPDATA%\AlphaCut-maxxing` on Windows, `~/Library/Application Support/AlphaCut-maxxing` on macOS and `$XDG_CONFIG_HOME/alphacut-maxxing` (default `~/.config/alphacut-maxxing`) on Linux.
- Each result is written atomically as `<name>_cutout.png` beside the original, with ` (2)`, ` (3)` suffixes when the name is taken. The result view shows the source resolution and the device that processed each image, and reports CPU fallback when the GPU path failed.

### Right-click integration

- **Windows Explorer**: the entry `AlphaCut-maxxing · 背景を透過` is registered per user under `HKCU\Software\Classes\SystemFileAssociations` for every supported extension, so no admin rights are needed and removal touches nothing else. Install it from the desktop app's **Settings** or with `alphacut menu install`; on Windows 11 it appears under **Show more options**.
- **macOS Finder**: installing writes the Quick Action bundle `AlphaCut-maxxing.workflow` into `~/Library/Services`, which adds **Quick Actions → AlphaCut-maxxing** to the Finder context menu for image files. The same `menu install` and **Settings** control covers it. The Quick Action invokes the app via `--cut`, while Finder **Open With** is intentionally not registered.
- **Linux desktop and file managers**: `alphacut menu install` (or the desktop app's **Settings**) installs a `.desktop` launcher, a hicolor PNG icon taken from `assets/icon-256.png`, a GNOME Files (Nautilus) script and a KDE Dolphin service menu, so the cutout action appears in the desktop application menu and in both file managers.
- `menu uninstall` removes the integration and `menu status` reports whether it is installed. Right-click integration covers Windows, macOS and Linux.
- Alternatively, [Flect](integrations/flect/README.md) can add BEN3 as the engine behind its own batch Explorer integration.

### CLI (`alphacut`)

```powershell
.\alphacut.exe cut photo.jpg illustration.png
.\alphacut.exe cut --backend cpu --threads 8 photo.jpg -o photo-alpha.png
.\alphacut.exe cut --backend gpu --adapter 0 --json photo.jpg
.\alphacut.exe cut --flip-ensemble photo.jpg
.\alphacut.exe cut --strength 30 photo.jpg
.\alphacut.exe doctor --json
.\alphacut.exe menu install
```

- `cut` accepts one or more images. `--backend` is `auto` (try the GPU, fall back to CPU), `cpu` or `gpu`; `--adapter` selects a DirectML device index on Windows; `--threads` sets the intra-op thread count; `--flip-ensemble` enables the mirrored second pass; `--strength <-100..100>` adjusts cutout aggressiveness (default `0`, positive removes faint fringes, negative preserves fine hair or semi-transparent detail); `--json` emits one JSON result per input; `--profile <prefix>` writes an ONNX Runtime profiling trace; `-o` routes a single input to one new PNG path.
- `doctor` prints the resolved model path, runtime library, requested backend, active device and any GPU fallback reason. `--json` emits the same report as JSON for scripts.
- `menu install` registers the right-click integration for the current user (it defaults to the desktop executable beside the CLI, and `--desktop <path>` points elsewhere), `menu uninstall` removes it, `menu status` reports its state.

### MCP server (`alphacut mcp`)

`alphacut mcp` serves the same engine over the Model Context Protocol on stdio for AI clients.

- `remove_background` takes `inputs` (1 to 64 absolute image paths), an optional `output` (absolute path to a new `.png`, for a single input), an optional `flip_ensemble` flag and an optional `strength` integer (`-100` to `100`, default `0`). It returns per-image success, output path, dimensions and device, and preserves the originals.
- `get_engine_status` reports the resolved model, runtime library, active backend and device so a client can check the setup before cutting. Until the first `remove_background` call initializes the session, `active_device` is `null` (`engine_loaded: false`).
- Keep the process running between calls to reuse the loaded model. The server runs with the same filesystem access as the user who launched it.

## Platform support

| Platform | Status | CPU | GPU | Native runtime |
| --- | --- | --- | --- | --- |
| Windows x64 | Verified on hardware | Yes | DirectML | `onnxruntime.dll` + `DirectML.dll` from `tools/install-runtime.ps1` (Windows ML 2.6.93, bundling ONNX Runtime 1.30.1) |
| macOS Apple Silicon (arm64) | Cross-platform implementation and CI build ready, native hardware validation pending | Yes | CoreML | `libonnxruntime.dylib` from `tools/install-runtime-macos.sh` (ONNX Runtime 1.31.1) |
| macOS Intel (x86_64) | Runs with a system runtime | Yes | Not available | Homebrew `onnxruntime` selected through `ALPHACUT_ORT` |
| Linux x64 / arm64 | First-class, with a prebuilt tarball, desktop GUI, CLI, MCP and right-click menus | Yes | NVIDIA CUDA EP via `ALPHACUT_ORT` (CUDA-enabled `libonnxruntime.so`, API 30+) | Bundled MIT ONNX Runtime 1.31.1 CPU (`libonnxruntime.so` + `libonnxruntime_providers_shared.so`), restaged by `tools/install-runtime-linux.sh` |

- `auto` tries the GPU first and falls back to CPU when the provider cannot initialize; every entrypoint reports the fallback.
- CoreML runs the graph as an `MLProgram` with the `FastPrediction` specialization strategy, static input shapes and all compute units. Compiled programs are cached in `~/Library/Caches/AlphaCut-maxxing/coreml-cache`, which `ALPHACUT_COREML_CACHE` can move.
- The pinned macOS NuGet package only ships the `osx-arm64` library. On an Intel Mac run `brew install onnxruntime` and export `ALPHACUT_ORT`, for example `/usr/local/lib/libonnxruntime.dylib`. `/opt/homebrew/lib` and `/usr/local/lib` are searched automatically on macOS.
- Linux is first-class. The release tarball `alphacut-maxxing-linux-x64.tar.gz` (with its `.sha256`) bundles the MIT-licensed ONNX Runtime 1.31.1 CPU libraries (`libonnxruntime.so` and `libonnxruntime_providers_shared.so`), staged by `tools/install-runtime-linux.sh` and packaged by `tools/package-linux.sh`. The NVIDIA CUDA EP activates when `ALPHACUT_ORT` points at a CUDA-enabled `libonnxruntime.so` exposing API 30 or later, and the system paths `/usr/local/lib` and `/usr/lib` remain fallbacks. `alphacut menu install` (or the desktop app's **Settings**) wires up the desktop launcher and the file-manager right-click entries.
- Runtime libraries must expose ONNX Runtime API 30 or later.
- `tools/package-macos.sh` assembles an `AlphaCut-maxxing.app` that targets macOS 14 or later, matching the pinned ONNX Runtime 1.31.1 arm64 dylib (`minos 14.0.0`), with the model under `Contents/Resources/model` and the runtime under `Contents/Frameworks`.

## Quick start

### Prebuilt releases

Download the archive for your platform from the GitHub Releases page together with its `.sha256` checksum, and unpack it. Each archive carries the executables, the runtime and model setup scripts, and the bundled third-party notices.

**Windows (`alphacut-maxxing-win-x64.zip`)**

```powershell
powershell -ExecutionPolicy Bypass -File .\install-runtime.ps1
powershell -ExecutionPolicy Bypass -File .\tools\prepare-model.ps1
.\alphacut-desktop.exe
```

`install-runtime.ps1` restores the runtime DLLs beside the executables. `tools\prepare-model.ps1` needs `uv` once and exports `model\ben3-1024.onnx` into the extracted folder. The scripts are invoked with `powershell -ExecutionPolicy Bypass -File` because entries of a downloaded ZIP carry a Zone.Identifier mark and the default execution policy would refuse to run them directly. Then launch `.\alphacut-desktop.exe`, or check the setup with `.\alphacut.exe doctor`.

**macOS (`alphacut-maxxing-macos-arm64.zip`)**

```bash
./tools/prepare-model.sh
xattr -dr com.apple.quarantine "AlphaCut-maxxing.app"
open "AlphaCut-maxxing.app"
```

The release ZIP already bundles the MIT-licensed `libonnxruntime.dylib` for Apple Silicon in `AlphaCut-maxxing.app/Contents/Frameworks`, so release downloaders only need `./tools/prepare-model.sh`, which exports the model to `~/Library/Application Support/AlphaCut-maxxing/model/ben3-1024.onnx`. The shipped bundle is ad-hoc signed, so remove the macOS quarantine mark with `xattr -dr com.apple.quarantine "AlphaCut-maxxing.app"` before opening it. Run `./install-runtime-macos.sh` only to reinstall the runtime or to switch to the standalone CLI outside the `.app`; it installs `libonnxruntime.dylib` into `~/Library/Application Support/AlphaCut-maxxing`. Open `AlphaCut-maxxing.app` without modifying the signed bundle.

**Linux (`alphacut-maxxing-linux-x64.tar.gz`)**

```bash
tar -xzf alphacut-maxxing-linux-x64.tar.gz
./tools/prepare-model.sh
./alphacut-desktop
```

The release tarball already bundles the MIT-licensed ONNX Runtime 1.31.1 CPU libraries (`libonnxruntime.so` and `libonnxruntime_providers_shared.so`), so release downloaders only need `./tools/prepare-model.sh`, which exports the model to `${XDG_DATA_HOME:-~/.local/share}/alphacut-maxxing/model/ben3-1024.onnx`. `./tools/install-runtime-linux.sh` re-stages the bundled runtime libraries if you reinstall or move the folder. `./alphacut-desktop` opens the GUI, `./alphacut cut` and `./alphacut doctor` drive and check the CLI, and `./alphacut menu install` adds the `.desktop` launcher plus the GNOME Files (Nautilus) and KDE Dolphin right-click entries.

### Windows

```powershell
cargo build --locked --release --target x86_64-pc-windows-msvc
.\tools\prepare-model.ps1
.\tools\install-runtime.ps1 -Destination .\target\x86_64-pc-windows-msvc\release
.\tools\package-windows.ps1 -WithRuntime -Model .\dist\model\ben3-1024.onnx -Zip
.\dist\alphacut-maxxing-win-x64\alphacut-desktop.exe
```

The build needs Rust 1.92+ and the MSVC Build Tools, and the model export needs `uv` once. In an extracted release folder, `.\install-runtime.ps1` restores the runtime DLLs beside the executables when they are missing.

### macOS

```bash
cargo build --locked --release
./tools/install-runtime-macos.sh --dest target/release
./tools/prepare-model.sh
./tools/package-macos.sh --model dist/model/ben3-1024.onnx --with-runtime --zip
open dist/alphacut-maxxing-macos/"AlphaCut-maxxing.app"
```

The build needs Rust 1.92+ and the Xcode Command Line Tools, and the model export needs `uv` once. Running `./tools/install-runtime-macos.sh` without `--dest` installs `libonnxruntime.dylib` into `~/Library/Application Support/AlphaCut-maxxing` so CLI or bundled installs can load it without modifying a signed `.app`. For CLI-only use without the `.app` bundle, run `target/release/alphacut`.

### Linux

```bash
cargo build --locked --release
export ALPHACUT_MODEL=/path/to/ben3-1024.onnx
export ALPHACUT_ORT=/path/to/libonnxruntime.so
./target/release/alphacut cut photo.jpg
```

Installing `libonnxruntime.so` under `/usr/local/lib` removes the need for `ALPHACUT_ORT`. `tools/install-runtime-linux.sh` stages the same MIT-licensed ONNX Runtime 1.31.1 CPU libraries (`libonnxruntime.so` and `libonnxruntime_providers_shared.so`) that the release tarball bundles, and a CUDA-enabled runtime (API 30 or later) selected through `ALPHACUT_ORT` unlocks the NVIDIA CUDA EP. `./target/release/alphacut-desktop` opens the GUI, which needs the X11/Wayland/Mesa dev stack at build time and a display server at runtime.

## Model preparation and export

`tools/prepare-model.ps1` (Windows) and `tools/prepare-model.sh` (macOS/Linux) produce the ONNX graph the engine loads. They download the pinned [BEN3 safetensors checkpoint](https://huggingface.co/StudioYebisu-ship-it/BEN3-safetensors-ComfyUI/tree/daa332318560b94800483f8670cbaf0c5dd1c4e9) and the pinned [ComfyUI-BEN3](https://github.com/yebisu0529-ship-it/ComfyUI-BEN3/tree/cfce04a13e61694af02745df5314a39ccf09498f) `ben3_runtime.py`, verify both SHA-256 checksums, create a uv-managed Python 3.13 environment with pinned export dependencies, and run `tools/export_ben3.py`, writing `dist/model/ben3-1024.onnx` by default. `--size 512|768|1024` selects the fixed input size, and `--weights`, `--reference` and `--output` reuse local files instead of the pinned downloads.

By default the exporter applies the selected-mask-head optimization, an approach taken from [ben3-mlx](https://github.com/kikutadev/ben3-mlx/tree/6788e4467a33e3d2dd15512c48c124e13c886830). The classifier's winning mask head is found with ArgMax and the graph is rewritten to Gather only that head's convolution weights before the final spatial and pointwise convolutions, so the two unused heads never execute. Pass `--all-mask-heads` (`-AllMaskHeads`) to export the original three-head graph for comparison.

The Rust engine handles the rest of the pipeline. It resizes input with Lanczos4 to the fixed size, normalizes with ImageNet mean/std, runs fixed-size inference, upscales the predicted alpha bilinearly back to the source resolution, and composes soft alpha where the input's existing alpha channel is multiplied by the predicted mask. Fully transparent pixels (`alpha == 0`) have their RGB channels zeroed, so removed background content is not retained and outputs stay compact, while the source's ICC color profile is preserved. Outputs are written atomically, so a partial PNG can never replace a file.

Resolution order for the model and the runtime (first match wins):

- The `--model` / `--ort` flags and the desktop **Settings** picker win first, then the `ALPHACUT_MODEL`, `ALPHACUT_ORT` and `ALPHACUT_COREML_CACHE` environment variables. The legacy `BEN3_MODEL`, `BEN3_ORT` and `BEN3_COREML_CACHE` spellings remain supported as fallbacks when the `ALPHACUT_*` variables are unset.
- Model fallback paths are `model/ben3-1024.onnx` beside the executable, `Contents/Resources/model` inside the macOS `.app` bundle, then the `model/ben3-1024.onnx` subdirectory of the per-user data folder (`%LOCALAPPDATA%\AlphaCut-maxxing\model\ben3-1024.onnx` on Windows, `~/Library/Application Support/AlphaCut-maxxing/model/ben3-1024.onnx` on macOS, `${XDG_DATA_HOME:-~/.local/share}/alphacut-maxxing/model/ben3-1024.onnx` on Linux).
- Runtime fallback paths start at the directory beside the executable. On macOS the search continues through `Contents/Frameworks` inside the `.app`, `/opt/homebrew/lib`, `/usr/local/lib` and `~/Library/Application Support/AlphaCut-maxxing`. On Linux it goes through `${XDG_DATA_HOME:-~/.local/share}/alphacut-maxxing`, `/usr/local/lib`, `/usr/lib`, `/usr/lib/x86_64-linux-gnu`, `/usr/lib/aarch64-linux-gnu` and `/usr/lib64`.
- Per-user data folders follow the new naming, `%LOCALAPPDATA%\AlphaCut-maxxing` on Windows, `~/Library/Application Support/AlphaCut-maxxing` on macOS and `${XDG_DATA_HOME:-~/.local/share}/alphacut-maxxing` on Linux, with the legacy `BEN3 Cutout` / `ben3-cutout` folders still honored as fallbacks. Runtime caches live in `~/Library/Caches/AlphaCut-maxxing/coreml-cache` on macOS and `${XDG_CACHE_HOME:-~/.cache}/alphacut-maxxing/runtime-cache` on Linux.

## MCP client configuration

Point your MCP client at the CLI's absolute path with `mcp` as the argument.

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

macOS `.app` installs use the binary inside the bundle.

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

Both `remove_background` and `get_engine_status` are then available to the client. For a local call, ask the client to remove the background from a file such as `C:\Photos\portrait.jpg` or `/Users/you/Photos/portrait.jpg`. It can write the PNG beside the input, or name a new `.png` path with `output` to write elsewhere.

## Numerical parity

`tools/check_parity.py` compares the Rust engine against the ComfyUI-BEN3 FP32 baseline, which runs the pinned reference implementation in PyTorch FP32 on CPU next to the exported `selected-head` graph. Results on the three reference images:

| Image | Size (px) | Alpha MAE (8-bit) | Max diff (8-bit) | IoU vs ComfyUI | GPU vs CPU IoU |
| --- | --- | --- | --- | --- | --- |
| `dog.jpg` | 1546x1213 | 0.0161 | 10 | 0.999809 | 1.000000 |
| `messi.jpg` | 548x342 | 0.0243 | 37 | 0.999244 | 1.000000 |
| `illustration.png` | 540x811 | 0.0130 | 12 | 0.999920 | 1.000000 |

IoU is the mask agreement at the half-alpha threshold. The GPU rows used DirectML on Windows, and the DirectML and CPU outputs stay within one 8-bit alpha step of each other on every sample.

## Flect integration

The [Flect integration](integrations/flect/README.md) patches a build of [Flect](https://github.com/Ko7ayuki/Flect/tree/9caf61b33995360e9e7b790532f7ddd7ca408bbb) pinned at `9caf61b33995360e9e7b790532f7ddd7ca408bbb` so its AI background-removal action calls AlphaCut-maxxing. Flect keeps its Explorer command, progress UI, cancellation and output naming. The patched build invokes `alphacut flect --manifest <file>`, where the manifest is a JSON list of input/output pairs. The CLI runs the batch in a single inference session and answers with one JSON line per file. Point the patched Flect at the CLI with the `FLECT_BEN3_EXE` environment variable.

## Upstream and licensing

- [PramaLLC/BEN3](https://github.com/PramaLLC/BEN3/tree/852e1a702beec9ab1d2fed2f09c9e36899f14c4e) provides the public multi-hypothesis generator. The commercial fusion network is proprietary.
- [ComfyUI-BEN3](https://github.com/yebisu0529-ship-it/ComfyUI-BEN3/tree/cfce04a13e61694af02745df5314a39ccf09498f) supplies the reference implementation and numerical baseline.
- [Studio Yebisu BEN3 safetensors](https://huggingface.co/StudioYebisu-ship-it/BEN3-safetensors-ComfyUI/tree/daa332318560b94800483f8670cbaf0c5dd1c4e9) supplies the verified checkpoint.
- [ben3-mlx](https://github.com/kikutadev/ben3-mlx/tree/6788e4467a33e3d2dd15512c48c124e13c886830) informed the selected-mask-head graph optimization.
- [Flect](https://github.com/Ko7ayuki/Flect/tree/9caf61b33995360e9e7b790532f7ddd7ca408bbb) provides the Explorer integration point and batch contract.

The application source is [MIT](LICENSE). DINOv3 carries its own separate license ([licenses/DINOv3.md](licenses/DINOv3.md)), distinct from this repository's MIT terms, so keep the [BEN3 notices](licenses/BEN3-MIT.txt) and the DINOv3 license file with distributed model files and their ONNX derivatives. [Flect's Apache 2.0 license](licenses/Flect-Apache-2.0.txt) goes with the Flect patch. Microsoft supplies and licenses the Windows ML runtime separately, and Windows bundles built with `tools/package-windows.ps1 -WithRuntime` redistribute it under Microsoft's separate redistributable terms, so keep `Windows-ML-LICENSE.txt` and `Windows-ML-ThirdPartyNotices.txt` with any bundle that ships the runtime. The macOS runtime installer stages `ONNXRuntime-LICENSE.txt` and `ONNXRuntime-ThirdPartyNotices.txt`, which also stay with any bundle that ships a runtime. All release packages also ship a consolidated attribution document, [licenses/THIRD-PARTY-NOTICES.md](licenses/THIRD-PARTY-NOTICES.md), covering the embedded fonts, the direct Rust crates and the model, integration and runtime notice files.
