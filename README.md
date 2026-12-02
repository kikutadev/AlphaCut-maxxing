# BEN3 Cutout

Remove image backgrounds locally on Windows with BEN3. Drop files into the desktop app, use the Explorer context menu, or let an AI client call the same Rust engine over MCP. Cutouts are saved as full-resolution RGBA PNGs with soft alpha. Originals are preserved.

## Windows quick start

1. Put the Windows x64 runtime DLLs beside both executables. If they are missing, run `install-runtime.ps1` in the extracted app folder.
2. Place the exported BEN3 graph at `model/ben3-1024.onnx`. The [model preparation steps](#build-from-source) generate it from the published safetensors weights.
3. Open `ben3-cutout-desktop.exe` and drop your images. **Choose images** and **Ctrl+O** also start a batch.

**Auto** tries DirectML and falls back to CPU on a runtime error. **Settings** also lets you choose CPU or GPU explicitly. The output view shows which device processed each image. PNG, JPEG, WebP, BMP and TIFF are supported for still images. Batch processing reuses the inference session.

In **Settings**, select **Add Explorer menu** to use **BEN3 Cutout · 背景を透過** on an image. On Windows 11, find it under **Show more options**. The menu belongs to the current Windows user and can be removed in Settings.

### 日本語

`ben3-cutout-desktop.exe` に画像をドロップすると、元画像の隣に `画像名_cutout.png` を保存します。同名の出力があると連番が付きます。設定の **Add Explorer menu** で、Windows 11 の右クリック → **その他のオプションを確認** からも実行できます。画像の推論はローカルで完結します。

## CLI and MCP

```powershell
.\ben3-cutout.exe cut photo.jpg illustration.png
.\ben3-cutout.exe cut --backend cpu --threads 8 photo.jpg -o photo-alpha.png
.\ben3-cutout.exe cut --backend gpu --adapter 0 --json photo.jpg
.\ben3-cutout.exe menu install
```

Use the executable's absolute path in your MCP client's stdio configuration. The tool `remove_background` accepts `inputs`, a list of 1–64 absolute image paths, and `output`, an optional absolute path to a new PNG for a single input. It returns per-image success, output path, dimensions, and device. Keep the MCP process running to reuse the loaded model across calls.

```json
{
  "mcpServers": {
    "ben3-cutout": {
      "command": "C:\\Apps\\BEN3 Cutout\\ben3-cutout.exe",
      "args": ["mcp"]
    }
  }
}
```

For a local call, ask the client to remove the background from a file such as `C:\Photos\portrait.jpg`. It can write the PNG beside the input or specify a different existing output folder. The stdio server runs with the same filesystem access as its launching user.

## Build from source

On Windows x64, install [Rust](https://rustup.rs/) 1.92 or newer and the Microsoft C++ Build Tools and Windows SDK. Install [uv](https://docs.astral.sh/uv/getting-started/installation/) for the one-time model export. The Windows package downloads its pinned runtime from Microsoft. The app itself uses the native ONNX Runtime library during inference.

```powershell
cargo build --locked --release --target x86_64-pc-windows-msvc
.\tools\prepare-model.ps1
.\tools\package-windows.ps1 -WithRuntime -Model .\dist\model\ben3-1024.onnx
.\dist\ben3-cutout-win-x64\ben3-cutout-desktop.exe
```

`prepare-model.ps1` verifies the pinned reference and checkpoint it downloads. Use `-Weights` to reuse an existing BEN3 safetensors file and `-Reference` for a local ComfyUI-BEN3 checkout. Model export requires Python and PyTorch once. Desktop, Explorer, CLI and MCP inference use the resulting ONNX graph directly.

The graph uses the public 1024×1024 BEN3 generator, graph pruning, and fixed-size inference. It gathers the weights for the classifier's winning mask head before running the final convolutions. Use `prepare-model.ps1 -AllMaskHeads` to export the original three-head graph for comparison. The Rust engine handles Lanczos4 input resizing, normalization, bilinear alpha resizing, and atomic output creation. Input alpha is multiplied by the predicted mask to preserve existing transparency. DirectML can assign supported graph partitions to the GPU and remaining operators to CPU.

`BEN3_MODEL` and `BEN3_ORT` can point to alternate local graph and runtime files. Dynamic libraries must expose ONNX Runtime API 30 or later. For provider diagnostics use `cut --profile path/to/trace-prefix`. The verified package is Windows x64. Apple Metal/MLX and other operating systems still need platform validation.

## Flect

The [Flect integration](integrations/flect/README.md) adds BEN3 to a build of Flect using its existing Explorer action and progress UI. It calls the Rust CLI once per batch and uses the same model as the standalone app.

## Upstream and licensing

- [PramaLLC/BEN3](https://github.com/PramaLLC/BEN3/tree/852e1a702beec9ab1d2fed2f09c9e36899f14c4e) provides the public multi-hypothesis generator. The commercial fusion network is proprietary.
- [ComfyUI-BEN3](https://github.com/yebisu0529-ship-it/ComfyUI-BEN3/tree/cfce04a13e61694af02745df5314a39ccf09498f) supplies the reference implementation and numerical baseline.
- [Studio Yebisu BEN3 safetensors](https://huggingface.co/StudioYebisu-ship-it/BEN3-safetensors-ComfyUI/tree/daa332318560b94800483f8670cbaf0c5dd1c4e9) supplies the verified checkpoint.
- [ben3-mlx](https://github.com/kikutadev/ben3-mlx/tree/6788e4467a33e3d2dd15512c48c124e13c886830) informed the selected-mask-head graph optimization.
- [Flect](https://github.com/Ko7ayuki/Flect/tree/9caf61b33995360e9e7b790532f7ddd7ca408bbb) provides the Explorer integration point and batch contract.

The application source is [MIT](LICENSE). Keep the [BEN3 notices](licenses/BEN3-MIT.txt) and [DINOv3 terms](licenses/DINOv3.md) with distributed model files and their ONNX derivatives. Keep [Flect's Apache 2.0 license](licenses/Flect-Apache-2.0.txt) with the Flect patch. Microsoft supplies and licenses the Windows ML runtime separately. The runtime setup includes its accompanying terms and notices.
